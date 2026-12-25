//! Reading places, bookmarks and read marks, kept in the reader's own Drive so
//! every device continues where another stopped. Off until it is turned on.
//!
//! The layout is Proton Stream's: a Drive device of its own, with one JSON file
//! per installation. Drive cannot merge, so an installation writes only its own
//! file and reads the others. Everything is a register, a key with a value and
//! the time it was set, and the newest time wins. That makes merging idempotent
//! and independent of order, at the price of trusting the devices' clocks.
//!
//! Keys name folders and files by their Drive node ids, which are the same on
//! every device. No file names, share links, passwords or local imports are
//! written; the file itself is end-to-end encrypted like any other in Drive.
use super::{Cloud, Doc, NodeKind, NodeUid, lock, now};
use anyhow::{Context, Result};
use proton_base_rs::rusqlite::{Connection, OptionalExtension, params};
use proton_drive_rs::{DeviceType, ProtonDriveClient};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    sync::Mutex,
};
use uuid::Uuid;

pub const DEVICE: &str = "proton-read";
const FOLDER: &str = "reading";
/// Raised only for a change an older build would misread; such a file is skipped.
const VERSION: u32 = 1;
/// An installation silent for this long has its file merged and trashed. If it
/// was only idle, it writes a new one on its next sync.
const RETIRE_AFTER_SECS: i64 = 90 * 24 * 60 * 60;
/// A clock may run this far ahead before its entries are dated by the server.
const SKEW_MS: i64 = 10 * 60 * 1000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Entry {
    value: serde_json::Value,
    updated: i64,
}
type Registers = BTreeMap<String, Entry>;

#[derive(Serialize, Deserialize)]
struct SyncFile {
    version: u32,
    entries: Registers,
}
#[derive(Serialize, Deserialize)]
struct PlaceValue {
    file: String,
    page: u32,
    rtl: bool,
}

// Recording. Each runs in the transaction that makes the change itself.

/// The part of a series id that is the same on every device: its folder's node
/// id. What precedes it names a source on this device only.
fn folder(series: &str) -> &str {
    series.split_once('/').map_or(series, |(_, folder)| folder)
}
fn put(db: &Connection, key: &str, value: serde_json::Value, time: i64) -> Result<()> {
    db.execute(
        "INSERT INTO register VALUES(?1,?2,?3) ON CONFLICT(key) DO UPDATE SET value=excluded.value,updated=excluded.updated",
        params![key, value.to_string(), time],
    )?;
    Ok(())
}
pub fn place(
    db: &Connection,
    series: &str,
    at: Option<(&NodeUid, u32, bool)>,
    time: i64,
) -> Result<()> {
    let value = at.map(|(file, page, rtl)| PlaceValue {
        file: file.to_string(),
        page,
        rtl,
    });
    put(
        db,
        &format!("place/{}", folder(series)),
        serde_json::to_value(value)?,
        time,
    )
}
pub fn bookmark(
    db: &Connection,
    series: &str,
    file: &NodeUid,
    page: u32,
    enabled: bool,
    time: i64,
) -> Result<()> {
    let key = format!("mark/{}/{file}/{page}", folder(series));
    put(db, &key, enabled.into(), time)
}
pub fn finished(db: &Connection, series: &str, value: bool, time: i64) -> Result<()> {
    let key = format!("finished/{}", folder(series));
    put(db, &key, value.into(), time)
}
pub fn seen(
    db: &Connection,
    series: &str,
    item: &str,
    read: Option<bool>,
    time: i64,
) -> Result<()> {
    let key = format!("seen/{}/{item}", folder(series));
    put(db, &key, read.into(), time)
}
/// Before the read marks of a series are dropped: say so for each of them.
pub fn clear_seen(db: &Connection, series: &str, time: i64) -> Result<()> {
    for item in db
        .prepare("SELECT item FROM seen WHERE series=?1")?
        .query_map([series], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?
    {
        seen(db, series, &item, None, time)?;
    }
    Ok(())
}
/// Forget what is recorded about the series of one source, unless another
/// source on this device holds the same folder.
pub fn forget_source(db: &Connection, source: &str) -> Result<()> {
    let ids = db
        .prepare("SELECT id,source=?1 FROM series")?
        .query_map([source], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<Vec<(String, bool)>, _>>()?;
    for (id, mine) in &ids {
        if *mine
            && !ids
                .iter()
                .any(|(other, mine)| !mine && folder(other) == folder(id))
        {
            for (key, _) in of_folder(db, folder(id))? {
                db.execute("DELETE FROM register WHERE key=?1", [key])?;
            }
        }
    }
    Ok(())
}

// Applying.

fn all(db: &Connection) -> Result<Registers> {
    db.prepare("SELECT key,value,updated FROM register")?
        .query_map([], |r| Ok((r.get(0)?, r.get::<_, String>(1)?, r.get(2)?)))?
        .map(|row| {
            let (key, value, updated) = row?;
            let value = serde_json::from_str(&value)?;
            Ok((key, Entry { value, updated }))
        })
        .collect()
}
fn of_folder(db: &Connection, folder: &str) -> Result<Registers> {
    let mut found = all(db)?;
    found.retain(|key, _| key.split('/').nth(1) == Some(folder));
    Ok(found)
}
/// Give a series that just appeared the state other devices left for it.
pub fn adopt(db: &Connection, series: &str) -> Result<()> {
    for (key, entry) in of_folder(db, folder(series))? {
        apply(db, series, &key, &entry)?;
    }
    Ok(())
}
/// Write one register into the tables the app reads. One that names a file or
/// value this device does not know is left for later.
fn apply(db: &Connection, series: &str, key: &str, entry: &Entry) -> Result<()> {
    let docs: Vec<Doc> = serde_json::from_slice(&db.query_row(
        "SELECT docs FROM series WHERE id=?1",
        [series],
        |r| r.get::<_, Vec<u8>>(0),
    )?)?;
    let doc = |uid: &str| docs.iter().find(|d| d.uid.to_string() == uid);
    let parts: Vec<&str> = key.splitn(3, '/').collect();
    let on = entry.value.as_bool();
    match (parts.as_slice(), on) {
        (["place", _], _) if entry.value.is_null() => {
            db.execute("DELETE FROM history WHERE series=?1", [series])?;
        }
        (["place", _], _) => {
            if let Ok(p) = serde_json::from_value::<PlaceValue>(entry.value.clone())
                && let Some(d) = doc(&p.file)
            {
                db.execute(
                    "INSERT OR REPLACE INTO history VALUES(?1,?2,?3,?4,?5)",
                    params![series, d.key(), p.page, p.rtl, entry.updated],
                )?;
            }
        }
        (["finished", _], Some(true)) => {
            db.execute("INSERT OR IGNORE INTO finished VALUES(?1)", [series])?;
        }
        (["finished", _], _) => {
            db.execute("DELETE FROM finished WHERE series=?1", [series])?;
        }
        (["seen", _, item], Some(read)) => {
            db.execute(
                "INSERT OR REPLACE INTO seen VALUES(?1,?2,?3)",
                params![series, item, read],
            )?;
        }
        (["seen", _, item], None) => {
            db.execute(
                "DELETE FROM seen WHERE series=?1 AND item=?2",
                [series, item],
            )?;
        }
        (["mark", _, rest], Some(on)) => {
            if let Some((file, page)) = rest.rsplit_once('/')
                && let Ok(page) = page.parse::<u32>()
                && let Some(d) = doc(file)
            {
                let sql = if on {
                    "INSERT OR IGNORE INTO marks VALUES(?1,?2,?3)"
                } else {
                    "DELETE FROM marks WHERE series=?1 AND substr(file,1,length(?2)+1)=?2||':' AND page=?3"
                };
                let file = if on { d.key() } else { file.to_owned() };
                db.execute(sql, params![series, file, page])?;
            }
        }
        _ => {}
    }
    Ok(())
}
/// Record state from before registers existed, or from before signing out.
fn export(db: &Connection) -> Result<()> {
    let mut found: Vec<(String, serde_json::Value, i64)> = vec![];
    let rows = db
        .prepare("SELECT s.id,s.docs,h.file,h.page,h.rtl,h.updated FROM series s JOIN history h ON h.series=s.id")?
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Vec<u8>>(1)?,
                r.get::<_, String>(2)?,
                (r.get(3)?, r.get(4)?, r.get(5)?),
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    for (series, docs, file, (page, rtl, updated)) in rows {
        let docs: Vec<Doc> = serde_json::from_slice(&docs)?;
        if let Some(doc) = docs.iter().find(|d| d.is(&file)) {
            let value = PlaceValue {
                file: doc.uid.to_string(),
                page,
                rtl,
            };
            found.push((
                format!("place/{}", folder(&series)),
                serde_json::to_value(value)?,
                updated,
            ));
        }
    }
    for (sql, kind) in [
        ("SELECT series,file,page FROM marks", "mark"),
        ("SELECT series,item,read FROM seen", "seen"),
        ("SELECT series,'',1 FROM finished", "finished"),
    ] {
        let rows = db
            .prepare(sql)?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<Vec<(String, String, u32)>, _>>()?;
        for (series, item, n) in rows {
            let folder = folder(&series);
            let (key, value) = match kind {
                "mark" => {
                    let uid = item.rsplit_once(':').map_or(&*item, |(uid, _)| uid);
                    (format!("mark/{folder}/{uid}/{n}"), true)
                }
                "seen" => (format!("seen/{folder}/{item}"), n != 0),
                _ => (format!("finished/{folder}"), true),
            };
            // The time is unknown, so anything another device recorded wins.
            found.push((key, value.into(), 1));
        }
    }
    for (key, value, time) in found {
        db.execute(
            "INSERT OR IGNORE INTO register VALUES(?1,?2,?3)",
            params![key, value.to_string(), time],
        )?;
    }
    Ok(())
}
/// Take over every entry that is newer than ours. Returns the series changed.
/// `uploaded` is when Drive received the file: an entry dated later came from a
/// clock running ahead, and must not win every later comparison. Using our own
/// time instead would let it win again on every sync.
fn merge(db: &Connection, incoming: &Registers, uploaded: i64) -> Result<Vec<String>> {
    let ours = all(db)?;
    let ids = db
        .prepare("SELECT id FROM series")?
        .query_map([], |r| r.get(0))?
        .collect::<Result<Vec<String>, _>>()?;
    let mut changed = vec![];
    for (key, entry) in incoming {
        let entry = Entry {
            value: entry.value.clone(),
            updated: if entry.updated > uploaded + SKEW_MS {
                uploaded
            } else {
                entry.updated
            },
        };
        // Equal times settle on the same value everywhere.
        let newer = ours.get(key).is_none_or(|o| {
            (entry.updated, entry.value.to_string()) > (o.updated, o.value.to_string())
        });
        let Some(of) = key.split('/').nth(1).filter(|_| newer) else {
            continue;
        };
        put(db, key, entry.value.clone(), entry.updated)?;
        for id in ids.iter().filter(|id| folder(id) == of) {
            apply(db, id, key, &entry)?;
            changed.push(id.clone());
        }
    }
    changed.sort();
    changed.dedup();
    Ok(changed)
}

// Drive.

#[derive(Clone)]
struct RemoteFile {
    uid: NodeUid,
    name: String,
    revision: Option<String>,
    modified: i64,
}
/// The few Drive operations sync needs; the tests have one in memory.
trait Store {
    async fn folders(&self, create: bool) -> Result<Vec<NodeUid>>;
    async fn list(&self, folder: &NodeUid) -> Result<Vec<RemoteFile>>;
    async fn download(&self, uid: &NodeUid) -> Result<Vec<u8>>;
    async fn create(&self, folder: &NodeUid, name: &str, bytes: &[u8]) -> Result<()>;
    async fn replace(&self, uid: &NodeUid, bytes: &[u8]) -> Result<()>;
    async fn trash(&self, uids: &[NodeUid]) -> Result<()>;
}
impl Store for ProtonDriveClient {
    /// Two installations can each create the device before seeing the other's.
    /// All of that name are read; the oldest is written to.
    async fn folders(&self, create: bool) -> Result<Vec<NodeUid>> {
        let mut devices: Vec<_> = self
            .enumerate_devices()
            .await?
            .into_iter()
            .filter(|d| d.name.as_deref().ok() == Some(DEVICE))
            .collect();
        devices.sort_by_key(|d| d.creation_time);
        if devices.is_empty() && create {
            devices.push(self.create_device(DEVICE, DeviceType::Linux).await?);
        }
        let mut folders = vec![];
        for d in &devices {
            folders.push(self.create_folder_path(&d.root_folder_uid, FOLDER).await?);
        }
        Ok(folders)
    }
    async fn list(&self, folder: &NodeUid) -> Result<Vec<RemoteFile>> {
        let uids = self.enumerate_folder_children_node_uids(folder).await?;
        if uids.is_empty() {
            return Ok(vec![]);
        }
        Ok(self
            // Names, revisions and times: no need to unlock every file's key.
            .enumerate_nodes_light(&uids)
            .await?
            .into_iter()
            .filter(|n| !n.trashed && n.name.ends_with(".json"))
            .filter_map(|n| {
                let NodeKind::File {
                    active_revision_id, ..
                } = n.kind
                else {
                    return None;
                };
                Some(RemoteFile {
                    uid: n.uid,
                    name: n.name,
                    revision: active_revision_id,
                    modified: n.modification_time,
                })
            })
            .collect())
    }
    async fn download(&self, uid: &NodeUid) -> Result<Vec<u8>> {
        Ok(self.download_file(uid).await?)
    }
    async fn create(&self, folder: &NodeUid, name: &str, bytes: &[u8]) -> Result<()> {
        self.upload_file(folder, name, "application/json", bytes)
            .await?;
        Ok(())
    }
    async fn replace(&self, uid: &NodeUid, bytes: &[u8]) -> Result<()> {
        Ok(self.upload_new_revision(uid, bytes).await?)
    }
    async fn trash(&self, uids: &[NodeUid]) -> Result<()> {
        for (_, outcome) in self.trash_nodes(uids).await? {
            outcome?;
        }
        Ok(())
    }
}

/// What was learned about the account's files, so an unchanged one is neither
/// downloaded nor written again.
#[derive(Default)]
pub struct Sync {
    read: Mutex<HashMap<String, (Option<String>, Registers)>>,
    written: Mutex<Option<Registers>>,
}
impl Sync {
    pub fn reset(&self) {
        lock(&self.read).clear();
        *lock(&self.written) = None;
    }
    /// Pull and merge every other installation's file, then write ours if it
    /// says anything new. The database is locked only between requests.
    async fn run<S: Store>(
        &self,
        store: &S,
        db: &Mutex<Connection>,
        own: &str,
        time: i64,
    ) -> Result<Vec<String>> {
        let folders = store.folders(true).await?;
        let own_name = format!("{own}.json");
        let (mut mine, mut others) = (None, vec![]);
        for folder in &folders {
            for file in store.list(folder).await? {
                if file.name == own_name {
                    mine.get_or_insert(file);
                } else {
                    others.push(file);
                }
            }
        }
        // Our own file counts once too: this device's records may be gone.
        let first = lock(&self.written).is_none();
        let mut incoming = vec![];
        let mut merged = vec![];
        for file in others.iter().chain(mine.iter().filter(|_| first)) {
            let known = lock(&self.read).get(&file.name).cloned();
            let entries = match known {
                Some((revision, entries)) if revision.is_some() && revision == file.revision => {
                    entries
                }
                _ => {
                    let bytes = store.download(&file.uid).await?;
                    // Another build's file, or a damaged one: leave it alone.
                    let Some(found) = serde_json::from_slice::<SyncFile>(&bytes)
                        .ok()
                        .filter(|f| f.version <= VERSION)
                    else {
                        continue;
                    };
                    lock(&self.read).insert(
                        file.name.clone(),
                        (file.revision.clone(), found.entries.clone()),
                    );
                    found.entries
                }
            };
            incoming.push((entries, file.modified * 1000));
            if file.name != own_name {
                merged.push(file);
            }
        }
        let (changed, entries) = {
            let mut db = lock(db);
            let tx = db.transaction()?;
            export(&tx)?;
            // Recorded before this device's clock was put right.
            tx.execute(
                "UPDATE register SET updated=?1 WHERE updated>?2",
                [time, time + SKEW_MS],
            )?;
            let mut changed = vec![];
            for (entries, uploaded) in &incoming {
                changed.extend(merge(&tx, entries, *uploaded)?);
            }
            let entries = all(&tx)?;
            tx.commit()?;
            (changed, entries)
        };
        let same = lock(&self.written).as_ref() == Some(&entries);
        if !(entries.is_empty() || same && mine.is_some()) {
            let bytes = serde_json::to_vec(&SyncFile {
                version: VERSION,
                entries: entries.clone(),
            })?;
            match &mine {
                Some(file) => store.replace(&file.uid, &bytes).await?,
                None => {
                    let folder = folders.first().context("No sync folder")?;
                    store.create(folder, &own_name, &bytes).await?
                }
            }
        }
        *lock(&self.written) = Some(entries);
        // Only after our file, which now carries what they held.
        let old: Vec<_> = merged
            .into_iter()
            .filter(|f| time / 1000 - f.modified >= RETIRE_AFTER_SECS)
            .map(|f| f.uid.clone())
            .collect();
        if !old.is_empty() {
            let _ = store.trash(&old).await;
        }
        Ok(changed)
    }
}

impl Cloud {
    fn setting(&self, name: &str) -> Result<Option<String>> {
        Ok(self
            .db()
            .query_row("SELECT value FROM setting WHERE name=?1", [name], |r| {
                r.get(0)
            })
            .optional()?)
    }
    fn set(&self, name: &str, value: &str) -> Result<()> {
        self.db().execute(
            "INSERT OR REPLACE INTO setting VALUES(?1,?2)",
            [name, value],
        )?;
        Ok(())
    }
    /// When this device last synced, in milliseconds, 0 if not yet. `None`
    /// while sync is off.
    pub fn synced(&self) -> Result<Option<i64>> {
        Ok(self.setting("sync")?.map(|v| v.parse().unwrap_or_default()))
    }
    /// Turn sync on or off. Off leaves what is in Drive where it is.
    pub fn set_sync(&self, on: bool) -> Result<()> {
        if on {
            self.account()?;
            return self.set("sync", "0");
        }
        self.sync.reset();
        self.db()
            .execute("DELETE FROM setting WHERE name='sync'", [])?;
        Ok(())
    }
    /// Sync once, if it is on. Returns the ids of the series other devices
    /// changed. The caller runs one at a time.
    pub fn sync_now(&self) -> Result<Vec<String>> {
        if self.synced()?.is_none() {
            return Ok(vec![]);
        }
        let account = self.account()?;
        let own = match self.setting("installation")? {
            Some(id) => id,
            None => {
                let id = Uuid::new_v4().simple().to_string();
                self.set("installation", &id)?;
                id
            }
        };
        let changed = self
            .rt
            .block_on(self.sync.run(&account.drive, &self.db, &own, now()))
            .context("Could not sync. It is tried again later.")?;
        {
            let mut books = lock(&self.books);
            for id in &changed {
                books.remove(id);
            }
        }
        // Not when it was turned off, or signed out, in the meantime.
        self.db().execute(
            "UPDATE setting SET value=?1 WHERE name='sync'",
            [now().to_string()],
        )?;
        Ok(changed)
    }
    /// Turn sync off and move every installation's file to Drive's trash.
    pub fn delete_synced(&self) -> Result<()> {
        let account = self.account()?;
        self.rt
            .block_on(async {
                let mut files = vec![];
                for folder in account.drive.folders(false).await? {
                    files.extend(account.drive.list(&folder).await?);
                }
                let uids: Vec<_> = files.into_iter().map(|f| f.uid).collect();
                if !uids.is_empty() {
                    Store::trash(&account.drive, &uids).await?;
                }
                Ok::<_, anyhow::Error>(())
            })
            .context("Could not delete the synced files. Check the connection.")?;
        self.set_sync(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{RemoteBook, SCHEMA, load};

    #[derive(Default)]
    struct Fake {
        files: Mutex<Vec<(RemoteFile, Vec<u8>)>>,
        writes: Mutex<usize>,
        /// The server's clock, in seconds.
        clock: Mutex<i64>,
    }
    fn uid(name: &str) -> NodeUid {
        NodeUid::new("v".into(), name.into())
    }
    impl Store for Fake {
        async fn folders(&self, _: bool) -> Result<Vec<NodeUid>> {
            Ok(vec![uid("folder")])
        }
        async fn list(&self, _: &NodeUid) -> Result<Vec<RemoteFile>> {
            Ok(lock(&self.files).iter().map(|f| f.0.clone()).collect())
        }
        async fn download(&self, uid: &NodeUid) -> Result<Vec<u8>> {
            let files = lock(&self.files);
            Ok(files.iter().find(|f| f.0.uid == *uid).unwrap().1.clone())
        }
        async fn create(&self, _: &NodeUid, name: &str, bytes: &[u8]) -> Result<()> {
            let file = RemoteFile {
                uid: uid(name),
                name: name.into(),
                revision: Some("1".into()),
                modified: *lock(&self.clock),
            };
            lock(&self.files).push((file, bytes.into()));
            *lock(&self.writes) += 1;
            Ok(())
        }
        async fn replace(&self, uid: &NodeUid, bytes: &[u8]) -> Result<()> {
            let mut writes = lock(&self.writes);
            *writes += 1;
            let mut files = lock(&self.files);
            let file = files.iter_mut().find(|f| f.0.uid == *uid).unwrap();
            file.0.revision = Some(format!("r{writes}"));
            file.0.modified = *lock(&self.clock);
            file.1 = bytes.into();
            Ok(())
        }
        async fn trash(&self, uids: &[NodeUid]) -> Result<()> {
            lock(&self.files).retain(|f| !uids.contains(&f.0.uid));
            Ok(())
        }
    }

    /// One device: the same folder, under a source id of its own.
    struct Device {
        db: Mutex<Connection>,
        sync: Sync,
        name: &'static str,
        series: String,
    }
    impl Device {
        fn new(name: &'static str) -> Result<Self> {
            let mut db = Connection::open_in_memory()?;
            SCHEMA.migrate(&mut db)?;
            let device = Self {
                db: Mutex::new(db),
                sync: Sync::default(),
                name,
                series: format!("{name}/v~harbor"),
            };
            device.add()?;
            Ok(device)
        }
        fn add(&self) -> Result<()> {
            let docs = ["one", "two"].map(|n| Doc {
                uid: uid(n),
                name: format!("Harbor {n}.cbz"),
                revision: Some(self.name.into()),
                size: None,
            });
            let db = lock(&self.db);
            db.execute(
                "INSERT INTO sources(id,label,root) VALUES(?1,?1,'')",
                [self.name],
            )?;
            db.execute(
                "INSERT INTO series(id,source,name,docs) VALUES(?1,?2,'Harbor',?3)",
                params![self.series, self.name, serde_json::to_vec(&docs)?],
            )?;
            adopt(&db, &self.series)
        }
        /// What [`Cloud::save`] does.
        fn read(&self, file: &str, page: u32, time: i64) -> Result<()> {
            let db = lock(&self.db);
            db.execute(
                "INSERT OR REPLACE INTO history VALUES(?1,?2,?3,1,?4)",
                params![self.series, format!("{}:x", uid(file)), page, time],
            )?;
            place(&db, &self.series, Some((&uid(file), page, true)), time)
        }
        fn mark(&self, on: bool, time: i64) -> Result<()> {
            let db = lock(&self.db);
            let entry = Entry {
                value: on.into(),
                updated: time,
            };
            bookmark(&db, &self.series, &uid("one"), 4, on, time)?;
            apply(&db, &self.series, "mark/v~harbor/v~one/4", &entry)
        }
        fn marks(&self) -> Result<u32> {
            Ok(lock(&self.db).query_row("SELECT count(*) FROM marks", [], |r| r.get(0))?)
        }
        fn book(&self) -> Result<RemoteBook> {
            load(&lock(&self.db), &self.series)
        }
        fn sync(&self, drive: &Fake, time: i64) -> Result<Vec<String>> {
            tokio::runtime::Builder::new_current_thread()
                .build()?
                .block_on(self.sync.run(drive, &self.db, self.name, time))
        }
    }

    #[test]
    fn the_newest_place_wins_in_any_order() -> Result<()> {
        let (drive, a, b) = (Fake::default(), Device::new("a")?, Device::new("b")?);
        a.read("one", 5, 100)?;
        b.read("two", 9, 200)?;
        a.sync(&drive, 300)?;
        assert!(b.sync(&drive, 300)?.is_empty());
        assert_eq!(b.book()?.resume, Some((1, 9)));
        assert_eq!(a.sync(&drive, 300)?, std::slice::from_ref(&a.series));
        assert_eq!(a.book()?.resume, Some((1, 9)));
        // Nothing new: nothing written.
        b.sync(&drive, 300)?;
        let writes = *lock(&drive.writes);
        a.sync(&drive, 400)?;
        b.sync(&drive, 400)?;
        assert_eq!(*lock(&drive.writes), writes);
        // No name of a series or file leaves the device.
        for (_, bytes) in lock(&drive.files).iter() {
            assert!(!String::from_utf8_lossy(bytes).contains("Harbor"));
        }
        Ok(())
    }

    #[test]
    fn a_removed_bookmark_stays_removed() -> Result<()> {
        let (drive, a, b) = (Fake::default(), Device::new("a")?, Device::new("b")?);
        a.mark(true, 100)?;
        a.sync(&drive, 100)?;
        b.sync(&drive, 100)?;
        assert_eq!(b.marks()?, 1);
        b.mark(false, 200)?;
        b.sync(&drive, 200)?;
        a.sync(&drive, 200)?;
        assert_eq!((a.marks()?, b.marks()?), (0, 0));
        Ok(())
    }

    #[test]
    fn a_clock_running_ahead_does_not_win_forever() -> Result<()> {
        let (drive, a, b) = (Fake::default(), Device::new("a")?, Device::new("b")?);
        let day = 24 * 60 * 60 * 1000;
        *lock(&drive.clock) = day / 1000;
        a.read("one", 5, 30 * day)?;
        a.sync(&drive, 30 * day)?;
        b.sync(&drive, day)?;
        assert_eq!(b.book()?.resume, Some((0, 5)));
        b.read("two", 1, day + 1)?;
        b.sync(&drive, day + 2)?;
        assert_eq!(b.book()?.resume, Some((1, 1)));
        // Once the clock is right again, the other device catches up too.
        a.sync(&drive, day)?;
        assert_eq!(a.book()?.resume, Some((1, 1)));
        Ok(())
    }

    #[test]
    fn a_folder_added_later_adopts_what_was_synced() -> Result<()> {
        let (drive, a, b) = (Fake::default(), Device::new("a")?, Device::new("b")?);
        lock(&b.db).execute_batch("DELETE FROM series; DELETE FROM sources;")?;
        a.read("two", 3, 100)?;
        {
            let db = lock(&a.db);
            finished(&db, &a.series, true, 100)?;
            seen(&db, &a.series, "c:7", Some(true), 100)?;
        }
        a.sync(&drive, 100)?;
        assert!(b.sync(&drive, 100)?.is_empty());
        lock(&b.db).execute_batch("PRAGMA foreign_keys=ON")?;
        b.add()?;
        let book = b.book()?;
        assert_eq!((book.resume, book.finished), (Some((1, 3)), true));
        assert_eq!(book.seen.get("c:7"), Some(&true));
        Ok(())
    }

    #[test]
    fn a_silent_installation_is_merged_then_retired() -> Result<()> {
        let (drive, a, b) = (Fake::default(), Device::new("a")?, Device::new("b")?);
        a.read("one", 5, 100)?;
        a.sync(&drive, 100)?;
        let later = (RETIRE_AFTER_SECS + 1) * 1000;
        b.sync(&drive, later)?;
        let names: Vec<_> = lock(&drive.files)
            .iter()
            .map(|f| f.0.name.clone())
            .collect();
        assert_eq!(names, ["b.json"]);
        assert_eq!(b.book()?.resume, Some((0, 5)));
        // Damaged and newer files are skipped, and left alone.
        lock(&drive.files)[0].1 = b"{\"version\":9,\"entries\":{}}".into();
        lock(&drive.files)[0].0.modified = later / 1000;
        a.sync(&drive, later)?;
        assert_eq!(lock(&drive.files).len(), 2);
        Ok(())
    }
}
