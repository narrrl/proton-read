//! Read-only Proton Drive catalogs. No share secrets or account tokens in SQLite.
mod auth;
mod metadata;
mod saved;
pub mod stream;
mod sync;
use anyhow::{Context, Result, ensure};
pub use auth::{Vault, verification_message};
pub use metadata::Match;
use proton_base_rs::{
    Schema, Step,
    rusqlite::{Connection, OptionalExtension, params},
};
use proton_drive_rs::{Node, NodeKind, ProtonDrivePublicLinkClient, ThumbnailType};
use proton_drive_tree_rs::{DriveTree, TreeSource, WalkOptions, walk};
use proton_media_rs::images::{ImageCache, ImageKey};
use proton_sdk::ids::NodeUid;
use read_core::Release;
pub use saved::Download;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard,
        atomic::AtomicBool,
    },
    time::{SystemTime, UNIX_EPOCH},
};

/// Archives kept parsed at once: the one being read and its neighbours.
const OPEN_ARCHIVES: usize = 4;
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
"),Step::Sql("CREATE TABLE artwork(id TEXT PRIMARY KEY REFERENCES matches(id) ON DELETE CASCADE, bytes BLOB NOT NULL);"),Step::Sql("
ALTER TABLE sources ADD COLUMN scanned INTEGER NOT NULL DEFAULT 0;
ALTER TABLE series ADD COLUMN added INTEGER NOT NULL DEFAULT 0;
ALTER TABLE details ADD COLUMN pages INTEGER NOT NULL DEFAULT 0;
CREATE TABLE seen(series TEXT NOT NULL REFERENCES series(id) ON DELETE CASCADE, item TEXT NOT NULL,
 read INTEGER NOT NULL, PRIMARY KEY(series,item));
CREATE TABLE finished(series TEXT PRIMARY KEY REFERENCES series(id) ON DELETE CASCADE);
CREATE TABLE saved(series TEXT NOT NULL, file TEXT NOT NULL, state TEXT NOT NULL,
 size INTEGER NOT NULL, done INTEGER NOT NULL DEFAULT 0, sizes TEXT NOT NULL DEFAULT '[]',
 path TEXT NOT NULL, error TEXT NOT NULL DEFAULT '', PRIMARY KEY(series,file));
CREATE TABLE register(key TEXT PRIMARY KEY, value TEXT NOT NULL, updated INTEGER NOT NULL);
CREATE TABLE setting(name TEXT PRIMARY KEY, value TEXT NOT NULL);
")]).application_id(0x50524432);

// Drive key resolution nests large futures, particularly in debug builds.
// Allow the same headroom for the block_on caller and spawned SDK work.
pub const DRIVE_STACK_BYTES: usize = 16 * 1024 * 1024;

/// The catalogs, the account and the block cache.
///
/// Every method takes `&self` and may run on any thread with enough stack
/// ([`DRIVE_STACK_BYTES`]), so a scan or a cover never holds up a page. Locks
/// are held for database and map access only, never across a request. The one
/// exception is `gate`: work that writes decrypted bytes holds it shared, and
/// signing out or removing a source takes it alone before wiping them.
pub struct Cloud {
    db: Mutex<Connection>,
    rt: Arc<Runtime>,
    auth: auth::Auth,
    trees: Mutex<HashMap<String, DriveTree>>,
    blocks: stream::Blocks,
    /// Encoded covers, kept between launches. `None` for an in-memory catalog.
    covers: Option<ImageCache>,
    /// Where offline copies live; see [`saved`].
    files: PathBuf,
    /// Recently read archives, most recent first. Prefetching the next or
    /// previous release must not evict the one being read.
    streams: Mutex<VecDeque<Arc<stream::Stream>>>,
    books: Mutex<HashMap<String, Arc<RemoteBook>>>,
    gate: RwLock<()>,
    /// Set to stop the download that is running.
    pause: AtomicBool,
    sync: sync::Sync,
}
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}
fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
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
    /// How far through the files of the series, 0 to 100.
    pub percent: u8,
    /// Read to the end, or marked so.
    pub finished: bool,
    /// When the series last gained a file, in milliseconds since the epoch.
    pub added: i64,
    pub files: usize,
    /// Files with an offline copy.
    pub saved: usize,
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
    /// Whether `key` names this file, at this revision or an earlier one. A
    /// replaced file keeps the reader's place and bookmarks.
    fn is(&self, key: &str) -> bool {
        key.rsplit_once(':').map_or(key, |(uid, _)| uid) == self.uid.to_string()
    }
    /// How this file is named in the read marks, at any revision.
    pub fn mark(&self) -> String {
        format!("f:{}", self.uid)
    }
    pub fn pdf(&self) -> bool {
        Release::is_pdf(&self.name)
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
/// How a chapter is named in the read marks.
pub fn chapter_mark(number: &str) -> String {
    format!("c:{number}")
}
#[derive(Clone)]
pub struct RemoteBook {
    pub id: String,
    pub name: String,
    pub source: String,
    pub docs: Vec<Doc>,
    pub resume: Option<(usize, usize)>,
    pub rtl: bool,
    pub info: String,
    pub chapters: Vec<(String, usize, usize)>,
    pub finished: bool,
    /// Pages of each file, 0 until it was opened once.
    pub pages: Vec<usize>,
    seen: HashMap<String, bool>,
}
impl RemoteBook {
    /// The chapter holding the resume point: the last one starting at or before it.
    pub fn at(&self) -> Option<usize> {
        let place = self.resume?;
        self.chapters.iter().rposition(|&(_, i, p)| (i, p) <= place)
    }
    pub fn chapter_read(&self, k: usize) -> bool {
        let mark = self.seen.get(&chapter_mark(&self.chapters[k].0));
        let file = || self.seen.get(&self.docs[self.chapters[k].1].mark());
        *mark
            .or_else(file)
            .unwrap_or(&(self.finished || self.at().is_some_and(|at| k < at)))
    }
    pub fn file_read(&self, i: usize) -> bool {
        *self
            .seen
            .get(&self.docs[i].mark())
            .unwrap_or(&(self.finished || self.resume.is_some_and(|(at, _)| i < at)))
    }
    /// The read marks that make up one file: its own, and its chapters'.
    pub fn file_keys(&self, i: usize) -> Vec<String> {
        let chapters = self.chapters.iter().filter(|c| c.1 == i);
        std::iter::once(self.docs[i].mark())
            .chain(chapters.map(|c| chapter_mark(&c.0)))
            .collect()
    }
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
        if n.trashed || !Release::is_readable(&n.name) {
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
        let covers = match &cache {
            Some(_) => Some(rt.block_on(ImageCache::open(path.with_extension("covers")))?),
            None => None,
        };
        let blocks = stream::Blocks::new(&rt, cache)?;
        let cloud = Self {
            db: Mutex::new(db),
            rt,
            auth,
            trees: Mutex::default(),
            blocks,
            covers,
            files: path.with_extension("saved"),
            streams: Mutex::default(),
            books: Mutex::default(),
            gate: RwLock::new(()),
            pause: AtomicBool::new(false),
            sync: sync::Sync::default(),
        };
        cloud.tidy_saved()?;
        Ok(cloud)
    }
    /// Held while decrypted bytes are read or stored. Take it once per piece
    /// of work: a second one while a sign-out waits would never be granted.
    pub fn guard(&self) -> RwLockReadGuard<'_, ()> {
        self.gate.read().unwrap_or_else(PoisonError::into_inner)
    }
    fn alone(&self) -> RwLockWriteGuard<'_, ()> {
        self.gate.write().unwrap_or_else(PoisonError::into_inner)
    }
    fn db(&self) -> MutexGuard<'_, Connection> {
        lock(&self.db)
    }
    pub fn username(&self) -> String {
        self.auth
            .account()
            .map(|a| a.session.username().to_string())
            .unwrap_or_default()
    }
    pub fn login(&self, user: &str, password: &str, answer: &str) -> Result<String> {
        self.rt.block_on(self.auth.login(user, password, answer))
    }
    pub fn cancel(&self) {
        self.auth.cancel()
    }
    /// Forget the account and everything decrypted with it: cached blocks and
    /// covers, offline copies, and its catalogs with their history.
    pub fn logout(&self) -> Result<()> {
        self.stop_downloads();
        let _alone = self.alone();
        lock(&self.streams).clear();
        lock(&self.books).clear();
        lock(&self.trees).clear();
        self.blocks.reset(&self.rt, true);
        self.clear_covers();
        self.sync.reset();
        self.rt.block_on(self.auth.logout())?;
        self.db().execute_batch(
            "DELETE FROM saved WHERE series IN (SELECT series.id FROM series JOIN sources ON series.source=sources.id WHERE owner IS NOT NULL);
             DELETE FROM matches WHERE id IN (SELECT series.id FROM series JOIN sources ON series.source=sources.id WHERE owner IS NOT NULL);
             DELETE FROM sources WHERE owner IS NOT NULL;
             DELETE FROM register; DELETE FROM setting WHERE name='sync';",
        )?;
        self.tidy_saved()
    }
    fn clear_covers(&self) {
        if let Some(covers) = &self.covers {
            self.rt.block_on(covers.clear());
        }
    }
    /// Bytes of downloaded blocks and covers that can be fetched again.
    pub fn cache_bytes(&self) -> u64 {
        self.blocks.cached_bytes() + self.covers.as_ref().map_or(0, |c| c.stats().stored_bytes)
    }
    pub fn clear_cache(&self) {
        let _alone = self.alone();
        self.blocks.clear_cache(&self.rt);
        self.clear_covers();
    }
    fn account(&self) -> Result<Arc<auth::Account>> {
        self.auth.account().context("Sign in to browse your Drive")
    }
    pub fn roots(&self) -> Result<Vec<Folder>> {
        let account = self.account()?;
        let drive = &account.drive;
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
    pub fn add_link(&self, label: &str, url: &str, password: String) -> Result<usize> {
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
    pub fn add_folder(&self, label: &str, id: &str) -> Result<usize> {
        let account = self.account()?;
        let owner = account.session.user_id().as_str().to_string();
        let tree = DriveTree::Account {
            client: account.drive.clone(),
            root: uid(id)?,
        };
        self.index(&Uuid::new_v4().to_string(), label, Some(owner), tree)
    }
    fn index(
        &self,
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
        let _alone = self.alone();
        let mut db = self.db();
        let tx = db.transaction()?;
        let time = now();
        tx.execute("INSERT INTO sources(id,label,owner,root,scanned) VALUES(?1,?2,?3,?4,?5) ON CONFLICT(id) DO UPDATE SET label=excluded.label,scanned=excluded.scanned",params![id,name,owner,root_id,time])?;
        let mut stale = tx
            .prepare("SELECT id,docs FROM series WHERE source=?1")?
            .query_map([id], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<Result<HashMap<String, Vec<u8>>, _>>()?;
        let mut fresh = vec![];
        for (folder, title, docs) in series {
            let key = format!("{id}/{folder}");
            let before = stale.remove(&key);
            // Only a file that was not there before makes a series new again.
            let known: Vec<Doc> = before
                .as_deref()
                .map(serde_json::from_slice)
                .transpose()?
                .unwrap_or_default();
            let gained = docs.iter().any(|d| known.iter().all(|k| k.uid != d.uid));
            tx.execute("INSERT INTO series(id,source,name,docs,added) VALUES(?1,?2,?3,?4,?5) ON CONFLICT(id) DO UPDATE SET name=excluded.name,docs=excluded.docs,added=CASE WHEN ?6 THEN excluded.added ELSE added END",
                params![key,id,title,serde_json::to_vec(&docs)?,time,gained])?;
            if before.is_none() {
                fresh.push(key);
            } else if gained {
                tx.execute("DELETE FROM finished WHERE series=?1", [&key])?;
            }
        }
        for key in stale.into_keys() {
            tx.execute("DELETE FROM matches WHERE id=?1", [&key])?;
            tx.execute("DELETE FROM saved WHERE series=?1", [&key])?;
            tx.execute("DELETE FROM series WHERE id=?1", [&key])?;
        }
        tx.commit()?;
        for key in fresh {
            sync::adopt(&db, &key)?;
        }
        drop(db);
        lock(&self.streams).clear();
        lock(&self.books).clear();
        self.blocks.reset(&self.rt, false);
        lock(&self.trees).insert(id.into(), tree);
        self.tidy_saved()?;
        Ok(count)
    }
    fn tree(&self, id: &str) -> Result<DriveTree> {
        if let Some(tree) = lock(&self.trees).get(id) {
            return Ok(tree.clone());
        }
        let (owner, root): (Option<String>, String) =
            self.db()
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
        lock(&self.trees).insert(id.into(), tree.clone());
        Ok(tree)
    }
    /// Rescan the sources last scanned more than `age` milliseconds ago.
    /// Returns whether any scan succeeded. A source that cannot be reached keeps
    /// its catalog and is tried again next time.
    pub fn refresh_stale(&self, age: i64) -> Result<bool> {
        let ids = self
            .db()
            .prepare("SELECT id FROM sources WHERE scanned<?1")?
            .query_map([now() - age], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(ids.iter().filter(|id| self.refresh(id).is_ok()).count() > 0)
    }
    pub fn refresh(&self, id: &str) -> Result<usize> {
        let (name, owner): (String, Option<String>) =
            self.db()
                .query_row("SELECT label,owner FROM sources WHERE id=?1", [id], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })?;
        lock(&self.trees).remove(id);
        let tree = self.tree(id)?;
        self.index(id, &name, owner, tree)
    }
    pub fn remove(&self, id: &str) -> Result<()> {
        self.stop_downloads();
        let is_link: bool =
            self.db()
                .query_row("SELECT owner IS NULL FROM sources WHERE id=?1", [id], |r| {
                    r.get(0)
                })?;
        if is_link {
            self.auth.vault.forget(id)?;
        }
        let _alone = self.alone();
        lock(&self.trees).remove(id);
        lock(&self.streams).clear();
        lock(&self.books).clear();
        self.blocks.reset(&self.rt, true);
        self.clear_covers();
        {
            let mut db = self.db();
            let tx = db.transaction()?;
            sync::forget_source(&tx, id)?;
            for sql in [
                "DELETE FROM matches WHERE id IN (SELECT id FROM series WHERE source=?1)",
                "DELETE FROM saved WHERE series IN (SELECT id FROM series WHERE source=?1)",
                "DELETE FROM sources WHERE id=?1",
            ] {
                tx.execute(sql, [id])?;
            }
            tx.commit()?;
        }
        self.tidy_saved()
    }
    pub fn sources(&self) -> Result<Vec<Folder>> {
        let db = self.db();
        let mut stmt =
            db.prepare("SELECT id,label,owner IS NULL FROM sources ORDER BY label COLLATE NOCASE")?;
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
        let db = self.db();
        let saved = db
            .prepare("SELECT series,file FROM saved WHERE state='saved'")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<std::collections::HashSet<(String, String)>, _>>()?;
        let mut stmt = db.prepare("SELECT s.id,s.source,s.name,s.docs,h.file,h.page,h.updated,s.added,f.series IS NOT NULL,
            (SELECT pages FROM details d WHERE d.series=s.id AND d.file=h.file)
            FROM series s LEFT JOIN history h ON h.series=s.id LEFT JOIN finished f ON f.series=s.id
            ORDER BY h.updated DESC,s.name COLLATE NOCASE")?;
        let mut rows = stmt.query([])?;
        let mut titles = vec![];
        while let Some(row) = rows.next()? {
            let docs: Vec<Doc> = serde_json::from_slice(row.get_ref(3)?.as_blob()?)?;
            let id: String = row.get(0)?;
            let file: Option<String> = row.get(4)?;
            let finished: bool = row.get(8)?;
            let position = file.and_then(|key| docs.iter().position(|d| d.is(&key)));
            let mut percent = 0;
            let detail = if let Some(i) = position {
                let page: u32 = row.get(5)?;
                let pages = row.get::<_, Option<u32>>(9)?.unwrap_or_default();
                let part = f64::from(page + 1) / f64::from(pages.max(page + 1));
                let part = if pages == 0 { 0.0 } else { part };
                percent = ((i as f64 + part) * 100.0 / docs.len() as f64).round() as u8;
                format!("{} · p. {}", docs[i].label(), page + 1)
            } else {
                summary(&docs)
            };
            titles.push(Title {
                source: row.get(1)?,
                name: row.get(2)?,
                detail,
                started: position.is_some(),
                updated: row.get::<_, Option<i64>>(6)?.unwrap_or_default(),
                percent: if finished { 100 } else { percent },
                finished,
                added: row.get(7)?,
                saved: docs
                    .iter()
                    .filter(|d| saved.contains(&(id.clone(), d.key())))
                    .count(),
                files: docs.len(),
                id,
            });
        }
        Ok(titles)
    }
    pub fn book(&self, id: &str) -> Result<Arc<RemoteBook>> {
        if let Some(book) = lock(&self.books).get(id) {
            return Ok(book.clone());
        }
        // Held while loading, so a change made meanwhile cannot be missed.
        let db = self.db();
        let book = Arc::new(load(&db, id)?);
        lock(&self.books).insert(id.into(), book.clone());
        Ok(book)
    }
    /// Change what is stored about a series, and drop the copy in memory.
    fn change<T>(&self, id: &str, work: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let mut db = self.db();
        let tx = db.transaction()?;
        let result = work(&tx)?;
        tx.commit()?;
        lock(&self.books).remove(id);
        Ok(result)
    }
    /// The cover of a series: a chosen match's artwork, then Drive's thumbnail.
    /// Drive has none for most archives; with `open` the first page stands in,
    /// which may download a few blocks. Without it, only what costs a
    /// thumbnail request is tried.
    pub fn cover(&self, id: &str, open: bool) -> Result<Vec<u8>> {
        let _guard = self.guard();
        let art = self.artwork(id).unwrap_or_default();
        if !art.is_empty() || id.starts_with("local:") {
            return Ok(art);
        }
        let book = self.book(id)?;
        let Some(doc) = book.docs.first() else {
            return Ok(vec![]);
        };
        let (source, version) = (
            doc.uid.to_string(),
            doc.revision.clone().unwrap_or_default(),
        );
        let key = ImageKey::new(&source, &version, "cover");
        if let Some(covers) = &self.covers
            && let Some(bytes) = self.rt.block_on(covers.get(&key))
        {
            return Ok(bytes);
        }
        let mut bytes = self
            .tree(&book.source)
            .ok()
            .and_then(|tree| {
                self.rt
                    .block_on(tree.download_thumbnail(&doc.uid, ThumbnailType::Thumbnail))
                    .ok()
                    .flatten()
            })
            .unwrap_or_default();
        if bytes.is_empty() && !doc.pdf() && (open || self.saved_path(&book, 0).is_some()) {
            bytes = self.stream(&book, 0)?.read(0)?;
        }
        if !bytes.is_empty()
            && let Some(covers) = &self.covers
        {
            self.rt.block_on(covers.put(&key, &bytes));
        }
        Ok(bytes)
    }
    /// An open archive. The caller holds [`Self::guard`].
    pub fn stream(&self, book: &RemoteBook, i: usize) -> Result<Arc<stream::Stream>> {
        let doc = book.docs.get(i).context("Unknown archive")?;
        ensure!(!doc.pdf(), "Save this PDF to read it");
        let key = format!("{}/{}", book.id, doc.key());
        {
            let mut streams = lock(&self.streams);
            if let Some(at) = streams.iter().position(|s| s.key == key) {
                let s = streams.remove(at).unwrap();
                streams.push_front(s.clone());
                return Ok(s);
            }
        }
        let range = match self.saved_range(&book.id, &doc.key())? {
            Some(range) => range,
            None => self
                .tree(&book.source)
                .and_then(|tree| {
                    let wanted = (tree, doc.uid.clone(), doc.revision.clone());
                    self.blocks.open(&self.rt, &key, wanted)
                })
                // Out of reach: an offline copy of an earlier revision will do.
                .or_else(|e| self.saved_older(&book.id, doc)?.ok_or(e))
                .context(
                    "Cannot open this archive. Check the connection or refresh its catalog.",
                )?,
        };
        let s = stream::Stream::open(key, doc.name.clone(), self.rt.clone(), range)
            .context("Unable to read the archive directory")?;
        let (chapters, pages) = (serde_json::to_string(&s.chapters)?, s.release.pages.len());
        self.change(&book.id, |db| {
            db.execute(
                "INSERT OR REPLACE INTO details(series,file,info,chapters,pages) VALUES(?1,?2,?3,?4,?5)",
                params![book.id, doc.key(), s.info, chapters, pages as u32],
            )?;
            Ok(())
        })?;
        let s = Arc::new(s);
        let mut streams = lock(&self.streams);
        streams.push_front(s.clone());
        streams.truncate(OPEN_ARCHIVES);
        Ok(s)
    }
    /// Record how many pages the platform counted in a PDF.
    pub fn set_pages(&self, id: &str, i: usize, pages: u32) -> Result<()> {
        let key = self.book(id)?.docs.get(i).context("Unknown file")?.key();
        self.change(id, |db| {
            db.execute(
                "INSERT OR REPLACE INTO details(series,file,info,chapters,pages) VALUES(?1,?2,'','[]',?3)",
                params![id, key, pages],
            )?;
            Ok(())
        })
    }
    pub fn save(&self, b: &RemoteBook, i: usize, p: u32, rtl: bool) -> Result<()> {
        let doc = b.docs.get(i).context("Unknown archive")?;
        let last = i + 1 == b.docs.len() && p as usize + 1 == b.pages[i];
        self.change(&b.id, |db| {
            let time = now();
            db.execute(
                "INSERT OR REPLACE INTO history VALUES(?1,?2,?3,?4,?5)",
                params![b.id, doc.key(), p, rtl, time],
            )?;
            sync::place(db, &b.id, Some((&doc.uid, p, rtl)), time)?;
            if last && db.execute("INSERT OR IGNORE INTO finished VALUES(?1)", [&b.id])? > 0 {
                sync::finished(db, &b.id, true, time)?;
            }
            Ok(())
        })
    }
    pub fn mark(&self, b: &RemoteBook, i: usize, p: u32, enabled: bool) -> Result<()> {
        let doc = b.docs.get(i).context("Unknown archive")?;
        self.change(&b.id, |db| {
            // Any revision of the file: a mark may predate the current one.
            db.execute(
                "DELETE FROM marks WHERE series=?1 AND page=?3 AND (file=?2 OR substr(file,1,length(?2)+1)=?2||':')",
                params![b.id, doc.uid.to_string(), p],
            )?;
            if enabled {
                db.execute(
                    "INSERT INTO marks VALUES(?1,?2,?3)",
                    params![b.id, doc.key(), p],
                )?;
            }
            sync::bookmark(db, &b.id, &doc.uid, p, enabled, now())
        })
    }
    pub fn marks(&self, b: &RemoteBook) -> Result<Vec<(usize, u32)>> {
        let db = self.db();
        let mut stmt = db.prepare("SELECT file,page FROM marks WHERE series=?1")?;
        let mut rows = stmt.query([&b.id])?;
        let mut out = vec![];
        while let Some(row) = rows.next()? {
            let file: String = row.get(0)?;
            if let Some(i) = b.docs.iter().position(|d| d.is(&file)) {
                out.push((i, row.get(1)?))
            }
        }
        out.sort();
        out.dedup();
        Ok(out)
    }
    /// Mark a whole series read, or unread again: that also forgets its place.
    /// Bookmarks stay either way.
    pub fn mark_series(&self, id: &str, read: bool) -> Result<()> {
        self.change(id, |db| {
            let time = now();
            sync::clear_seen(db, id, time)?;
            db.execute("DELETE FROM seen WHERE series=?1", [id])?;
            if read {
                db.execute("INSERT OR IGNORE INTO finished VALUES(?1)", [id])?;
            } else {
                db.execute("DELETE FROM finished WHERE series=?1", [id])?;
                db.execute("DELETE FROM history WHERE series=?1", [id])?;
                sync::place(db, id, None, time)?;
            }
            sync::finished(db, id, read, time)
        })
    }
    /// Mark chapters ([`chapter_mark`]) or files ([`Doc::mark`]) read or unread.
    pub fn mark_items(&self, id: &str, items: &[String], read: bool) -> Result<()> {
        self.change(id, |db| {
            let time = now();
            for item in items {
                db.execute(
                    "INSERT OR REPLACE INTO seen VALUES(?1,?2,?3)",
                    params![id, item, read],
                )?;
                sync::seen(db, id, item, Some(read), time)?;
            }
            Ok(())
        })
    }
}
fn load(db: &Connection, id: &str) -> Result<RemoteBook> {
    let (source, name, data): (String, String, Vec<u8>) = db.query_row(
        "SELECT source,name,docs FROM series WHERE id=?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let docs: Vec<Doc> = serde_json::from_slice(&data)?;
    let last: Option<(String, u32, bool)> = db
        .query_row(
            "SELECT file,page,rtl FROM history WHERE series=?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let rtl = last.as_ref().is_none_or(|(_, _, rtl)| *rtl);
    let resume = last.and_then(|(file, page, _)| {
        docs.iter()
            .position(|d| d.is(&file))
            .map(|i| (i, page as usize))
    });
    let mut info = summary(&docs);
    let mut chapters = vec![];
    let mut pages = vec![];
    let details = db
        .prepare("SELECT file,info,chapters,pages FROM details WHERE series=?1")?
        .query_map([id], |r| {
            Ok((r.get::<_, String>(0)?, (r.get(1)?, r.get(2)?, r.get(3)?)))
        })?
        .collect::<Result<HashMap<_, (String, String, u32)>, _>>()?;
    let mut has_info = false;
    for (i, d) in docs.iter().enumerate() {
        let before = chapters.len();
        let detail = details.get(&d.key());
        pages.push(detail.map_or(0, |d| d.2 as usize));
        if let Some((text, entries, _)) = detail {
            if !has_info && !text.is_empty() {
                info.push('\n');
                info.push_str(text);
                has_info = true;
            }
            for (num, start, _) in serde_json::from_str::<Vec<(String, usize, usize)>>(entries)? {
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
    let finished = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM finished WHERE series=?1)",
        [id],
        |r| r.get(0),
    )?;
    let seen = db
        .prepare("SELECT item,read FROM seen WHERE series=?1")?
        .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    Ok(RemoteBook {
        id: id.into(),
        source,
        name,
        docs,
        resume,
        rtl,
        info,
        chapters,
        finished,
        pages,
        seen,
    })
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

/// A vault without an account in it.
#[cfg(test)]
struct EmptyVault;
#[cfg(test)]
impl Vault for EmptyVault {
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
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separate_catalogs_with_overlapping_releases() -> Result<()> {
        let cloud = Cloud::new(Path::new(":memory:"), Arc::new(EmptyVault))?;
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
            cloud.db().execute(
                "INSERT INTO sources(id,label,root) VALUES(?1,?1,'root')",
                [id],
            )?;
            cloud.db().execute(
                "INSERT INTO series(id,source,name,docs) VALUES(?1,?1,'Harbor',?2)",
                params![id, serde_json::to_vec(&docs)?],
            )?;
            cloud.db().execute(
                "INSERT INTO details VALUES(?1,?2,'Author','[[\"186\",100,120]]',120)",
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
                .db()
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
