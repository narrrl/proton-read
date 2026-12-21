//! Read-only Proton Drive catalogs. No share secrets or account tokens in SQLite.
mod auth;
mod metadata;
pub mod stream;
use anyhow::{Context, Result, ensure};
pub use auth::{Vault, verification_message};
pub use metadata::Match;
use proton_base_rs::{
    Schema, Step,
    rusqlite::{Connection, OptionalExtension, params},
};
use proton_drive_rs::{Node, NodeKind, ProtonDrivePublicLinkClient, ThumbnailType};
use proton_drive_tree_rs::{DriveTree, TreeSource, WalkOptions, walk};
use proton_sdk::ids::NodeUid;
use read_core::Release;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, VecDeque},
    path::Path,
    sync::Arc,
};

/// Archives kept parsed at once: the one being read and its neighbours.
const OPEN_ARCHIVES: usize = 3;
use tokio::runtime::Runtime;
use uuid::Uuid;

const SCHEMA:Schema=Schema::new(&[Step::Sql("
CREATE TABLE sources(id TEXT PRIMARY KEY, label TEXT NOT NULL, owner TEXT, root TEXT NOT NULL);
CREATE TABLE series(id TEXT PRIMARY KEY, source TEXT NOT NULL REFERENCES sources(id) ON DELETE CASCADE,
 name TEXT NOT NULL, docs BLOB NOT NULL);
CREATE TABLE history(series TEXT PRIMARY KEY REFERENCES series(id) ON DELETE CASCADE,
 file TEXT NOT NULL, page INTEGER NOT NULL, rtl INTEGER NOT NULL, updated INTEGER NOT NULL);
CREATE TABLE marks(series TEXT REFERENCES series(id) ON DELETE CASCADE, file TEXT, page INTEGER,
 PRIMARY KEY(series,file,page));
CREATE TABLE details(series TEXT REFERENCES series(id) ON DELETE CASCADE, file TEXT, info TEXT, chapters TEXT,
 PRIMARY KEY(series,file));
CREATE TABLE matches(id TEXT PRIMARY KEY, data BLOB NOT NULL);
"),Step::Sql("CREATE TABLE artwork(id TEXT PRIMARY KEY REFERENCES matches(id) ON DELETE CASCADE, bytes BLOB NOT NULL);")]).application_id(0x50524432);

// Drive key resolution nests large futures, particularly in debug builds.
// Allow the same headroom for the block_on caller and spawned SDK work.
pub const DRIVE_STACK_BYTES: usize = 16 * 1024 * 1024;

pub struct Cloud {
    db: Connection,
    rt: Arc<Runtime>,
    auth: auth::Auth,
    trees: HashMap<String, DriveTree>,
    blocks: stream::Blocks,
    /// Recently read archives, most recent first. Prefetching the next or
    /// previous release must not evict the one being read.
    streams: VecDeque<stream::Stream>,
}
pub struct Folder {
    pub id: String,
    pub name: String,
    pub kind: String,
}
pub struct Title {
    pub id: String,
    pub source: String,
    pub name: String,
    pub detail: String,
    pub started: bool,
    /// Milliseconds since the epoch of the last saved page, 0 when unread.
    pub updated: i64,
    /// Files before the current one, out of all files, 0 to 100.
    pub percent: u8,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Doc {
    pub uid: NodeUid,
    pub name: String,
    pub revision: Option<String>,
    pub size: Option<u64>,
}
impl Doc {
    pub fn chapter(&self) -> Option<u32> {
        Release::chapter_number(&self.name)?.parse().ok()
    }
    pub fn key(&self) -> String {
        format!(
            "{}:{}",
            self.uid,
            self.revision.as_deref().unwrap_or_default()
        )
    }
    pub fn volume(&self) -> Option<u32> {
        Release::volume_number(&self.name)
    }
    pub fn label(&self) -> String {
        if let Some(v) = self.volume() {
            format!("Volume {v}")
        } else if let Some(n) = Release::chapter_number(&self.name) {
            format!("Chapter {n}")
        } else {
            self.name.clone()
        }
    }
}
pub struct RemoteBook {
    pub id: String,
    pub name: String,
    pub source: String,
    pub docs: Vec<Doc>,
    pub resume: Option<(usize, usize)>,
    pub rtl: bool,
    pub info: String,
    pub chapters: Vec<(String, usize, usize)>,
}
#[derive(Serialize, Deserialize)]
struct Link {
    url: String,
    password: Option<String>,
}
fn uid(id: &str) -> Result<NodeUid> {
    Ok(serde_json::from_str(id)?)
}
fn folder(uid: NodeUid, name: String, kind: &str) -> Result<Folder> {
    Ok(Folder {
        id: serde_json::to_string(&uid)?,
        name,
        kind: kind.into(),
    })
}
fn archive(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("zip") || ext.eq_ignore_ascii_case("cbz"))
}
fn sort_docs(docs: &mut [Doc]) {
    docs.sort_by(|a, b| {
        b.volume()
            .is_some()
            .cmp(&a.volume().is_some())
            .then(a.volume().cmp(&b.volume()))
            .then_with(|| read_core::natural(&a.name, &b.name))
    });
}
fn group(nodes: Vec<Node>) -> Vec<(NodeUid, String, Vec<Doc>)> {
    let folders: HashMap<_, _> = nodes
        .iter()
        .filter(|n| n.is_folder() && !n.trashed)
        .map(|n| (n.uid.clone(), n.name.clone()))
        .collect();
    let mut by_parent = HashMap::<NodeUid, (String, Vec<Doc>)>::new();
    for n in nodes {
        if n.trashed || !archive(&n.name) {
            continue;
        }
        if let NodeKind::File {
            active_revision_id,
            claimed_size,
            ..
        } = n.kind
        {
            let (key, title) = n
                .parent_uid
                .and_then(|uid| folders.get(&uid).map(|name| (uid, name.clone())))
                .unwrap_or_else(|| (n.uid.clone(), n.name.clone()));
            by_parent
                .entry(key)
                .or_insert_with(|| (title, vec![]))
                .1
                .push(Doc {
                    uid: n.uid,
                    name: n.name,
                    revision: active_revision_id,
                    size: claimed_size.and_then(|n| n.try_into().ok()),
                });
        }
    }
    by_parent
        .into_iter()
        .map(|(id, (name, mut docs))| {
            sort_docs(&mut docs);
            (id, name, docs)
        })
        .collect()
}

impl Cloud {
    pub fn new(path: &Path, vault: Arc<dyn Vault>) -> Result<Self> {
        let mut db = Connection::open(path)?;
        db.pragma_update(None, "foreign_keys", true)?;
        SCHEMA.migrate(&mut db)?;
        let rt = Arc::new(
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .thread_stack_size(DRIVE_STACK_BYTES)
                .enable_all()
                .build()?,
        );
        let auth = {
            let _guard = rt.enter();
            auth::Auth::restore(vault)?
        };
        // Blocks persist beside the database, except for an in-memory one.
        let cache = (path != Path::new(":memory:")).then(|| path.with_extension("blocks"));
        let blocks = stream::Blocks::new(&rt, cache)?;
        Ok(Self {
            db,
            rt,
            auth,
            trees: HashMap::new(),
            blocks,
            streams: VecDeque::new(),
        })
    }
    pub fn username(&self) -> String {
        self.auth
            .account
            .as_ref()
            .map(|a| a.session.username().to_string())
            .unwrap_or_default()
    }
    pub fn login(&mut self, user: &str, password: &str, answer: &str) -> Result<String> {
        self.rt.block_on(self.auth.login(user, password, answer))
    }
    pub fn cancel(&mut self) {
        self.auth.cancel()
    }
    pub fn logout(&mut self) -> Result<()> {
        self.streams.clear();
        // Decrypted blocks of the account's files must not outlive the session.
        self.blocks.reset(&self.rt, true);
        self.trees.clear();
        self.rt.block_on(self.auth.logout())?;
        self.db.execute("DELETE FROM matches WHERE id IN (SELECT series.id FROM series JOIN sources ON series.source=sources.id WHERE owner IS NOT NULL)",[])?;
        self.db
            .execute("DELETE FROM sources WHERE owner IS NOT NULL", [])?;
        Ok(())
    }
    fn account(&self) -> Result<&auth::Account> {
        self.auth
            .account
            .as_ref()
            .context("Sign in to browse your Drive")
    }
    pub fn roots(&self) -> Result<Vec<Folder>> {
        let drive = &self.account()?.drive;
        self.rt.block_on(async {
            let root = drive
                .get_my_files_folder()
                .await
                .context("Unable to load My files. Check your connection or sign in again.")?;
            let mut places = vec![folder(root.uid, "My files".into(), "Drive")?];
            for device in drive
                .enumerate_devices()
                .await
                .context("Unable to list your devices")?
            {
                places.push(folder(
                    device.root_folder_uid,
                    device.name.unwrap_or_else(|_| "Unnamed device".into()),
                    "Devices",
                )?);
            }
            Ok(places)
        })
    }
    pub fn children(&self, id: &str) -> Result<Vec<Folder>> {
        let root = uid(id)?;
        let tree = DriveTree::Account {
            root: root.clone(),
            client: self.account()?.drive.clone(),
        };
        let nodes = self
            .rt
            .block_on(tree.children(&root))
            .context("Unable to list this folder")?;
        let mut folders = nodes
            .into_iter()
            .filter(|n| n.is_folder() && !n.trashed)
            .map(|n| folder(n.uid, n.name, "Folder"))
            .collect::<Result<Vec<_>>>()?;
        folders.sort_by_key(|f| f.name.to_lowercase());
        Ok(folders)
    }
    fn visitor(&self, link: &Link) -> Result<DriveTree> {
        ensure!(
            link.url.starts_with("https://drive.proton.me/urls/")
                || link.url.starts_with("https://drive.proton.com/urls/"),
            "Paste a Proton Drive share URL including its #fragment"
        );
        let client = self
            .rt
            .block_on(ProtonDrivePublicLinkClient::open(
                auth::config(),
                link.url.trim(),
                link.password.as_deref(),
            ))
            .map_err(|_| {
                anyhow::anyhow!("Cannot open this share. Check the URL, password and connection.")
            })?;
        Ok(DriveTree::PublicLink(Box::new(client)))
    }
    pub fn add_link(&mut self, label: &str, url: &str, password: String) -> Result<usize> {
        let link = Link {
            url: url.trim().into(),
            password: (!password.is_empty()).then_some(password),
        };
        let tree = self.visitor(&link)?;
        let id = Uuid::new_v4().to_string();
        self.auth.vault.put(&id, &serde_json::to_string(&link)?)?;
        let result = self.index(&id, label, None, tree);
        if result.is_err() {
            let _ = self.auth.vault.forget(&id);
        }
        result
    }
    pub fn add_folder(&mut self, label: &str, id: &str) -> Result<usize> {
        let account = self.account()?;
        let owner = account.session.user_id().as_str().to_string();
        let tree = DriveTree::Account {
            client: account.drive.clone(),
            root: uid(id)?,
        };
        self.index(&Uuid::new_v4().to_string(), label, Some(owner), tree)
    }
    fn index(
        &mut self,
        id: &str,
        label: &str,
        owner: Option<String>,
        tree: DriveTree,
    ) -> Result<usize> {
        let root = self
            .rt
            .block_on(tree.root_node())
            .context("Cannot open this folder")?;
        let name = if label.trim().is_empty() {
            root.name.clone()
        } else {
            label.trim().to_owned()
        };
        let root_id = serde_json::to_string(&root.uid)?;
        let nodes = if root.is_file() {
            vec![root]
        } else {
            self.rt
                .block_on(walk(
                    &tree,
                    root,
                    &WalkOptions::default().with_max_folders(10000),
                    |_| {},
                ))
                .context("Scan failed. Your previous catalog is unchanged.")?
        };
        let series = group(nodes);
        ensure!(
            !series.is_empty(),
            "No CBZ or ZIP archives found. Existing catalogs were left unchanged."
        );
        let count = series.len();
        let tx = self.db.transaction()?;
        tx.execute("INSERT INTO sources VALUES(?1,?2,?3,?4) ON CONFLICT(id) DO UPDATE SET label=excluded.label",params![id,name,owner,root_id])?;
        let mut stale = tx
            .prepare("SELECT id FROM series WHERE source=?1")?
            .query_map([id], |row| row.get::<_, String>(0))?
            .collect::<Result<std::collections::HashSet<_>, _>>()?;
        for (folder, title, docs) in series {
            let key = format!("{id}/{folder}");
            stale.remove(&key);
            tx.execute("INSERT INTO series VALUES(?1,?2,?3,?4) ON CONFLICT(id) DO UPDATE SET name=excluded.name,docs=excluded.docs",params![key,id,title,serde_json::to_vec(&docs)?])?;
        }
        for key in stale {
            tx.execute("DELETE FROM matches WHERE id=?1", [&key])?;
            tx.execute("DELETE FROM series WHERE id=?1", [&key])?;
        }
        tx.commit()?;
        self.streams.clear();
        self.blocks.reset(&self.rt, false);
        self.trees.insert(id.into(), tree);
        Ok(count)
    }
    fn tree(&mut self, id: &str) -> Result<DriveTree> {
        if let Some(tree) = self.trees.get(id) {
            return Ok(tree.clone());
        }
        let (owner, root): (Option<String>, String) =
            self.db
                .query_row("SELECT owner,root FROM sources WHERE id=?1", [id], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })?;
        let tree = if let Some(user) = owner {
            let account = self.account()?;
            ensure!(
                account.session.user_id().as_str() == user,
                "This catalog belongs to another account"
            );
            DriveTree::Account {
                client: account.drive.clone(),
                root: uid(&root)?,
            }
        } else {
            self.visitor(&serde_json::from_str(
                &self
                    .auth
                    .vault
                    .load(id)?
                    .context("Please add the share again")?,
            )?)?
        };
        self.trees.insert(id.into(), tree.clone());
        Ok(tree)
    }
    pub fn refresh(&mut self, id: &str) -> Result<usize> {
        let (name, owner): (String, Option<String>) =
            self.db
                .query_row("SELECT label,owner FROM sources WHERE id=?1", [id], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })?;
        self.trees.remove(id);
        let tree = self.tree(id)?;
        self.index(id, &name, owner, tree)
    }
    pub fn remove(&mut self, id: &str) -> Result<()> {
        let is_link: bool =
            self.db
                .query_row("SELECT owner IS NULL FROM sources WHERE id=?1", [id], |r| {
                    r.get(0)
                })?;
        if is_link {
            self.auth.vault.forget(id)?;
        }
        self.trees.remove(id);
        self.streams.clear();
        self.blocks.reset(&self.rt, true);
        let tx = self.db.transaction()?;
        tx.execute(
            "DELETE FROM matches WHERE id IN (SELECT id FROM series WHERE source=?1)",
            [id],
        )?;
        tx.execute("DELETE FROM sources WHERE id=?1", [id])?;
        tx.commit()?;
        Ok(())
    }
    pub fn sources(&self) -> Result<Vec<Folder>> {
        let mut stmt = self
            .db
            .prepare("SELECT id,label,owner IS NULL FROM sources ORDER BY label COLLATE NOCASE")?;
        Ok(stmt
            .query_map([], |r| {
                Ok(Folder {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    kind: if r.get::<_, bool>(2)? {
                        "Public share"
                    } else {
                        "Proton Drive"
                    }
                    .into(),
                })
            })?
            .collect::<Result<_, _>>()?)
    }
    pub fn titles(&self) -> Result<Vec<Title>> {
        let mut stmt=self.db.prepare("SELECT s.id,s.source,s.name,s.docs,h.file,h.page,h.updated FROM series s LEFT JOIN history h ON h.series=s.id ORDER BY h.updated DESC,s.name COLLATE NOCASE")?;
        let mut rows = stmt.query([])?;
        let mut titles = vec![];
        while let Some(row) = rows.next()? {
            let docs: Vec<Doc> = serde_json::from_slice(row.get_ref(3)?.as_blob()?)?;
            let file: Option<String> = row.get(4)?;
            let position = docs.iter().position(|d| file.as_deref() == Some(&d.key()));
            let current = position.map(|i| &docs[i]);
            let percent = position.map_or(0, |i| (i * 100 / docs.len().max(1)) as u8);
            let detail = if let Some(d) = current {
                format!("{} · p. {}", d.label(), row.get::<_, u32>(5)? + 1)
            } else {
                summary(&docs)
            };
            titles.push(Title {
                id: row.get(0)?,
                source: row.get(1)?,
                name: row.get(2)?,
                detail,
                started: current.is_some(),
                updated: row.get::<_, Option<i64>>(6)?.unwrap_or_default(),
                percent,
            });
        }
        Ok(titles)
    }
    pub fn book(&self, id: &str) -> Result<RemoteBook> {
        let (source, name, data): (String, String, Vec<u8>) = self.db.query_row(
            "SELECT source,name,docs FROM series WHERE id=?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let docs: Vec<Doc> = serde_json::from_slice(&data)?;
        let last: Option<(String, u32, bool)> = self
            .db
            .query_row(
                "SELECT file,page,rtl FROM history WHERE series=?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let rtl = last.as_ref().is_none_or(|(_, _, rtl)| *rtl);
        let resume = last.and_then(|(file, page, _)| {
            docs.iter()
                .position(|d| d.key() == file)
                .map(|i| (i, page as usize))
        });
        let mut info = summary(&docs);
        let mut chapters = vec![];
        let mut stmt = self
            .db
            .prepare("SELECT file,info,chapters FROM details WHERE series=?1")?;
        let details = stmt
            .query_map([id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    (r.get::<_, String>(1)?, r.get::<_, String>(2)?),
                ))
            })?
            .collect::<Result<HashMap<_, _>, _>>()?;
        let mut has_info = false;
        for (i, d) in docs.iter().enumerate() {
            let before = chapters.len();
            if let Some((text, entries)) = details.get(&d.key()) {
                if !has_info && !text.is_empty() {
                    info.push('\n');
                    info.push_str(text);
                    has_info = true;
                }
                for (num, start, _) in serde_json::from_str::<Vec<(String, usize, usize)>>(entries)?
                {
                    chapters.push((num, i, start));
                }
            }
            if chapters.len() == before
                && d.volume().is_none()
                && let Some(n) = Release::chapter_number(&d.name)
            {
                chapters.push((n, i, 0));
            }
        }
        // Stable ordering keeps the collected edition first when singles overlap.
        chapters.sort_by(|a, b| read_core::natural(&a.0, &b.0));
        chapters.dedup_by(|a, b| a.0 == b.0);
        Ok(RemoteBook {
            id: id.into(),
            source,
            name,
            docs,
            resume,
            rtl,
            info,
            chapters,
        })
    }
    pub fn cover(&mut self, book: &RemoteBook) -> Result<Vec<u8>> {
        let tree = self.tree(&book.source)?;
        Ok(self
            .rt
            .block_on(tree.download_thumbnail(&book.docs[0].uid, ThumbnailType::Thumbnail))
            .ok()
            .flatten()
            .unwrap_or_default())
    }
    pub fn stream(&mut self, book: &RemoteBook, i: usize) -> Result<&mut stream::Stream> {
        let doc = book.docs.get(i).context("Unknown archive")?;
        let key = format!("{}/{}", book.id, doc.key());
        if let Some(at) = self.streams.iter().position(|s| s.key == key) {
            let s = self.streams.remove(at).unwrap();
            self.streams.push_front(s);
        } else {
            let tree = self.tree(&book.source)?;
            let range = self
                .blocks
                .open(
                    &self.rt,
                    &key,
                    (tree, doc.uid.clone(), doc.revision.clone()),
                )
                .context(
                    "Cannot open this archive. Check the connection or refresh its catalog.",
                )?;
            let s = stream::Stream::open(key, doc.name.clone(), self.rt.clone(), range)
                .context("Unable to read the archive directory")?;
            self.db.execute(
                "INSERT OR REPLACE INTO details VALUES(?1,?2,?3,?4)",
                params![
                    book.id,
                    doc.key(),
                    s.info,
                    serde_json::to_string(&s.chapters)?
                ],
            )?;
            self.streams.push_front(s);
            self.streams.truncate(OPEN_ARCHIVES);
        }
        Ok(self.streams.front_mut().unwrap())
    }
    pub fn save(&self, b: &RemoteBook, i: usize, p: u32, rtl: bool) -> Result<()> {
        let key = b.docs.get(i).context("Unknown archive")?.key();
        self.db.execute(
            "INSERT OR REPLACE INTO history VALUES(?1,?2,?3,?4,unixepoch('subsec')*1000)",
            params![b.id, key, p, rtl],
        )?;
        Ok(())
    }
    pub fn mark(&self, b: &RemoteBook, i: usize, p: u32, enabled: bool) -> Result<()> {
        let key = b.docs.get(i).context("Unknown archive")?.key();
        self.db.execute(
            if enabled {
                "INSERT OR IGNORE INTO marks VALUES(?1,?2,?3)"
            } else {
                "DELETE FROM marks WHERE series=?1 AND file=?2 AND page=?3"
            },
            params![b.id, key, p],
        )?;
        Ok(())
    }
    pub fn marks(&self, b: &RemoteBook) -> Result<Vec<(usize, u32)>> {
        let mut stmt = self
            .db
            .prepare("SELECT file,page FROM marks WHERE series=?1")?;
        let mut rows = stmt.query([&b.id])?;
        let mut out = vec![];
        while let Some(row) = rows.next()? {
            let file: String = row.get(0)?;
            if let Some(i) = b.docs.iter().position(|d| d.key() == file) {
                out.push((i, row.get(1)?))
            }
        }
        out.sort();
        Ok(out)
    }
}
fn summary(docs: &[Doc]) -> String {
    let volumes = docs.iter().filter(|d| d.volume().is_some()).count();
    let singles = docs.len() - volumes;
    let mut parts = vec![];
    for (n, title) in [(volumes, "volume"), (singles, "archive")] {
        if n > 0 {
            parts.push(format!("{n} {title}{}", if n > 1 { "s" } else { "" }));
        }
    }
    if let Some(bytes) = docs.iter().map(|d| d.size).sum::<Option<u64>>() {
        parts.push(format!("{:.1} MB", bytes as f64 / 1e6));
    }
    parts.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Empty;
    impl Vault for Empty {
        fn load(&self, _: &str) -> Result<Option<String>> {
            Ok(None)
        }
        fn put(&self, _: &str, _: &str) -> Result<()> {
            unreachable!()
        }
        fn forget(&self, _: &str) -> Result<()> {
            Ok(())
        }
    }
    #[test]
    fn separate_catalogs_with_overlapping_releases() -> Result<()> {
        let mut cloud = Cloud::new(Path::new(":memory:"), Arc::new(Empty))?;
        let mut docs = [
            "Harbor 187 (2024).cbz",
            "Harbor v20.cbz",
            "Harbor v9.cbz",
            "Harbor 186.cbz",
        ]
        .map(|name| Doc {
            uid: NodeUid::new("v".into(), name.into()),
            name: name.into(),
            revision: None,
            size: None,
        });
        sort_docs(&mut docs);
        assert_eq!(docs[0].volume(), Some(9));
        assert_eq!(docs[2].chapter(), Some(186));
        for id in ["a", "b"] {
            cloud
                .db
                .execute("INSERT INTO sources VALUES(?1,?1,NULL,'root')", [id])?;
            cloud.db.execute(
                "INSERT INTO series VALUES(?1,?1,'Harbor',?2)",
                params![id, serde_json::to_vec(&docs)?],
            )?;
            cloud.db.execute(
                "INSERT INTO details VALUES(?1,?2,'Author','[[\"186\",100,120]]')",
                params![id, docs[1].key()],
            )?;
            let book = cloud.book(id)?;
            assert_eq!(
                book.chapters,
                vec![("186".into(), 1, 100), ("187".into(), 3, 0)]
            );
            cloud.mark(&book, 1, 100, true)?;
            cloud.save(&book, 1, 101, false)?;
            cloud.choose(
                id,
                Some(Match {
                    id: 9,
                    title: "Harbor".into(),
                    info: "Writer".into(),
                    image: "https://example.invalid/".into(),
                }),
            )?;
            assert!(cloud.artwork(id)?.is_empty());
            cloud
                .db
                .execute("INSERT INTO artwork VALUES(?1,x'0102')", [id])?;
            assert_eq!(cloud.artwork(id)?, vec![1, 2]);
        }
        cloud.remove("a")?;
        assert!(cloud.matching("a")?.is_none());
        assert_eq!(cloud.matching("b")?.unwrap().id, 9);
        assert_eq!(cloud.titles()?.len(), 1);
        let b = cloud.book("b")?;
        assert_eq!(b.resume, Some((1, 101)));
        assert_eq!(cloud.marks(&b)?, vec![(1, 100)]);
        cloud.choose("b", None)?;
        assert!(cloud.matching("b")?.is_none());
        assert!(cloud.artwork("b")?.is_empty());
        assert!(cloud.artwork("a")?.is_empty());
        Ok(())
    }
}

/// Debug instrumentation only. No account, cookies, redirect or login attempt.
#[cfg(all(target_os = "android", debug_assertions))]
pub fn probe_drive_tls() -> String {
    use std::error::Error;
    let Ok(rt) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return "runtime failed".into();
    };
    rt.block_on(async {
        let Ok(client) = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(12))
            .redirect(reqwest::redirect::Policy::none())
            .build()
        else {
            return "client failed".into();
        };
        match client
            .head(proton_sdk::config::DEFAULT_BASE_URL)
            .send()
            .await
        {
            Ok(response) => format!("TLS OK, HTTP {}", response.status().as_u16()),
            Err(e) => {
                let mut source = e.source();
                let mut reason = "connection failed";
                while let Some(cause) = source {
                    let msg = cause.to_string().to_lowercase();
                    for tag in [
                        "revoked",
                        "unknownissuer",
                        "expired",
                        "native verifier",
                        "dns error",
                        "invalid certificate",
                        "timed out",
                    ] {
                        if msg.contains(tag) {
                            reason = tag;
                            break;
                        }
                    }
                    source = cause.source();
                }
                reason.into()
            }
        }
    })
}
