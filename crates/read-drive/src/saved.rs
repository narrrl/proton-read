//! Offline copies of Drive files.
//!
//! A copy is written block by block to `<n>.part` and renamed once it is
//! complete, so its length always says how much of it is good and a download
//! picks up where it stopped. Copies live beside the block cache but outside
//! its budget: nothing but the reader, or signing out, removes one.
use super::{Cloud, Doc, NodeUid, RemoteBook};
use anyhow::{Context, Result, ensure};
use futures_util::StreamExt;
use proton_base_rs::rusqlite::{Connection, OptionalExtension, params};
use proton_media_rs::stream::{FileBlocks, RangeStream};
use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{Arc, atomic::Ordering},
};
use uuid::Uuid;

/// Memory for blocks of an offline copy, which reads from flash.
const OFFLINE_RING: u64 = 32 * 1024 * 1024;

/// One offline copy, or the wish for one.
pub struct Download {
    pub series: String,
    pub name: String,
    /// The file's place in the series, and its label there.
    pub release: usize,
    pub label: String,
    /// `queued`, `running`, `paused`, `failed` or `saved`.
    pub state: String,
    pub size: u64,
    pub done: u64,
    pub error: String,
}

/// What stopped a download.
enum Stop {
    Stopped,
    /// Its row is gone: removed by the reader, or the account signed out.
    Removed,
}

impl Cloud {
    /// Drop files no row speaks for, and put an interrupted download back in line.
    pub(super) fn tidy_saved(&self) -> Result<()> {
        let db = self.db();
        db.execute("UPDATE saved SET state='queued' WHERE state='running'", [])?;
        let known = db
            .prepare("SELECT path FROM saved")?
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<Result<std::collections::HashSet<_>, _>>()?;
        let Ok(entries) = fs::read_dir(&self.files) else {
            return Ok(());
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if !known.contains(name.trim_end_matches(".part")) {
                let _ = fs::remove_file(entry.path());
            }
        }
        Ok(())
    }
    fn file(&self, name: &str) -> PathBuf {
        self.files.join(name)
    }
    /// Queue files of a series, or retry ones that failed or were paused.
    pub fn save_files(&self, id: &str, releases: &[usize]) -> Result<()> {
        let book = self.book(id)?;
        let mut db = self.db();
        let tx = db.transaction()?;
        for &i in releases {
            let doc = book.docs.get(i).context("Unknown file")?;
            tx.execute(
                "INSERT INTO saved(series,file,state,size,path) VALUES(?1,?2,'queued',?3,?4)
                 ON CONFLICT(series,file) DO UPDATE SET state='queued',error='' WHERE state IN ('failed','paused')",
                params![id, doc.key(), doc.size.unwrap_or(0) as i64, Uuid::new_v4().simple().to_string()],
            )?;
        }
        Ok(tx.commit()?)
    }
    /// Delete offline copies, or take files out of the queue.
    pub fn unsave_files(&self, id: &str, releases: &[usize]) -> Result<()> {
        let book = self.book(id)?;
        {
            let db = self.db();
            for &i in releases {
                let doc = book.docs.get(i).context("Unknown file")?;
                forget(&db, id, &doc.uid, None)?;
            }
        }
        // Open archives may be reading the copy that is about to go.
        super::lock(&self.streams).retain(|s| !s.key.starts_with(id));
        self.tidy_running()
    }
    /// [`Self::tidy_saved`] without touching a download that is under way.
    fn tidy_running(&self) -> Result<()> {
        let running: Option<(String, String)> = self
            .db()
            .query_row(
                "SELECT series,file FROM saved WHERE state='running'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        self.tidy_saved()?;
        if let Some((series, file)) = running {
            self.db().execute(
                "UPDATE saved SET state='running' WHERE series=?1 AND file=?2 AND state='queued'",
                params![series, file],
            )?;
        }
        Ok(())
    }
    pub fn downloads(&self) -> Result<Vec<Download>> {
        let rows = self
            .db()
            .prepare("SELECT series,file,state,size,done,error FROM saved ORDER BY rowid")?
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    (r.get(2)?, r.get(5)?),
                    (r.get::<_, i64>(3)?, r.get::<_, i64>(4)?),
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let mut list = vec![];
        for (series, file, (state, error), (size, done)) in rows {
            let Ok(book) = self.book(&series) else {
                continue;
            };
            let Some(release) = book.docs.iter().position(|d| d.is(&file)) else {
                continue;
            };
            list.push(Download {
                name: book.name.clone(),
                release,
                label: book.docs[release].label(),
                // A copy of an earlier revision stays readable, but the file
                // as it is now is not saved.
                state: if state == "saved" && book.docs[release].key() != file {
                    "outdated".into()
                } else {
                    state
                },
                size: size as u64,
                done: done as u64,
                error,
                series,
            });
        }
        Ok(list)
    }
    /// Stop after the current block. The file goes back in the queue.
    pub fn stop_downloads(&self) {
        self.pause.store(true, Ordering::SeqCst);
    }
    /// Pause everything that is waiting or running.
    pub fn pause_downloads(&self) -> Result<()> {
        self.db().execute(
            "UPDATE saved SET state='paused' WHERE state IN ('queued','running')",
            [],
        )?;
        self.stop_downloads();
        Ok(())
    }
    /// Download the next queued file to the end. Returns false when nothing is
    /// queued or the download was stopped, so a worker loops until it does.
    /// Only one thread may run this.
    pub fn download_next(&self) -> Result<bool> {
        self.pause.store(false, Ordering::SeqCst);
        let next: Option<(String, String, String)> = self
            .db()
            .query_row(
                "SELECT series,file,path FROM saved WHERE state='queued' ORDER BY rowid LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((series, file, path)) = next else {
            return Ok(false);
        };
        self.set_state(&series, &file, "running", "")?;
        match self.download(&series, &file, &path) {
            Ok(None) => Ok(true),
            Ok(Some(Stop::Removed)) => {
                let _ = fs::remove_file(self.file(&format!("{path}.part")));
                Ok(true)
            }
            Ok(Some(Stop::Stopped)) => {
                self.db().execute(
                    "UPDATE saved SET state='queued' WHERE series=?1 AND file=?2 AND state='running'",
                    params![series, file],
                )?;
                Ok(false)
            }
            Err(e) => {
                let full = e.chain().any(|c| {
                    c.downcast_ref::<io::Error>()
                        .is_some_and(|e| e.kind() == io::ErrorKind::StorageFull)
                });
                let text = if full {
                    "Not enough storage on this device.".to_owned()
                } else {
                    e.to_string()
                };
                self.set_state(&series, &file, "failed", &text)?;
                Ok(true)
            }
        }
    }
    fn set_state(&self, series: &str, file: &str, state: &str, error: &str) -> Result<()> {
        self.db().execute(
            "UPDATE saved SET state=?3,error=?4 WHERE series=?1 AND file=?2",
            params![series, file, state, error],
        )?;
        Ok(())
    }
    fn download(&self, series: &str, file: &str, path: &str) -> Result<Option<Stop>> {
        let book = self.book(series)?;
        let doc = book
            .docs
            .iter()
            .find(|d| d.key() == file)
            .context("This file changed. Save it again.")?;
        let range = {
            let _guard = self.guard();
            let wanted = (
                self.tree(&book.source)?,
                doc.uid.clone(),
                doc.revision.clone(),
            );
            self.blocks
                .open_for_copy(&self.rt, &format!("{series}/{file}"), wanted)
                .context("Cannot reach this file. Check the connection.")?
        };
        self.copy(series, file, path, &range, &doc.uid)
    }
    /// Append the missing blocks of `range` to the partial copy, then publish it.
    fn copy(
        &self,
        series: &str,
        file: &str,
        path: &str,
        range: &RangeStream<String>,
        uid: &NodeUid,
    ) -> Result<Option<Stop>> {
        fs::create_dir_all(&self.files)?;
        let part = self.file(&format!("{path}.part"));
        let mut out = OpenOptions::new().create(true).append(true).open(&part)?;
        let (first, mut done) = whole_blocks(range.block_sizes(), out.metadata()?.len());
        out.set_len(done)?;
        let sizes = serde_json::to_string(range.block_sizes())?;
        let mut blocks = range.blocks_in_order(first, 2);
        while let Some(block) = self.rt.block_on(blocks.next()) {
            let block = block.context("The connection was lost. Try again.")?;
            let _guard = self.guard();
            if self.pause.load(Ordering::SeqCst) {
                return Ok(Some(Stop::Stopped));
            }
            out.write_all(&block)?;
            done += block.len() as u64;
            let alive = self.db().execute(
                "UPDATE saved SET done=?3,size=?4,sizes=?5 WHERE series=?1 AND file=?2",
                params![series, file, done as i64, range.size() as i64, sizes],
            )?;
            if alive == 0 {
                return Ok(Some(Stop::Removed));
            }
        }
        out.sync_all()?;
        ensure!(
            out.metadata()?.len() == range.size(),
            "The download is incomplete. Try again."
        );
        let _guard = self.guard();
        fs::rename(&part, self.file(path))?;
        let db = self.db();
        db.execute(
            "UPDATE saved SET state='saved',done=size WHERE series=?1 AND file=?2",
            params![series, file],
        )?;
        let old = forget(&db, series, uid, Some(file))?;
        drop(db);
        for name in old {
            let _ = fs::remove_file(self.file(&name));
        }
        // The next page comes from the copy, not from the network.
        super::lock(&self.streams).retain(|s| s.key != format!("{series}/{file}"));
        Ok(None)
    }
    pub(super) fn saved_range(
        &self,
        series: &str,
        file: &str,
    ) -> Result<Option<RangeStream<String>>> {
        let row: Option<(String, String)> = self
            .db()
            .query_row(
                "SELECT path,sizes FROM saved WHERE series=?1 AND file=?2 AND state='saved'",
                [series, file],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((path, sizes)) = row else {
            return Ok(None);
        };
        let path = self.file(&path);
        if !path.exists() {
            return Ok(None);
        }
        let blocks = FileBlocks::new(file.to_owned(), path, serde_json::from_str(&sizes)?);
        Ok(Some(RangeStream::offline(
            file.to_owned(),
            Arc::new(blocks),
            OFFLINE_RING,
        )))
    }
    /// A copy of any revision of `doc`.
    pub(super) fn saved_older(
        &self,
        series: &str,
        doc: &Doc,
    ) -> Result<Option<RangeStream<String>>> {
        let files = self
            .db()
            .prepare("SELECT file FROM saved WHERE series=?1 AND state='saved'")?
            .query_map([series], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        match files.iter().find(|f| doc.is(f)) {
            Some(file) => self.saved_range(series, file),
            None => Ok(None),
        }
    }
    /// The offline copy of a file, for the platform's PDF renderer.
    pub fn saved_path(&self, book: &RemoteBook, i: usize) -> Option<PathBuf> {
        let path: String = self
            .db()
            .query_row(
                "SELECT path FROM saved WHERE series=?1 AND file=?2 AND state='saved'",
                params![book.id, book.docs.get(i)?.key()],
                |r| r.get(0),
            )
            .ok()?;
        Some(self.file(&path)).filter(|p| p.exists())
    }
    /// Bytes on disk, finished or not.
    pub fn saved_bytes(&self) -> u64 {
        let size = |dir: &Path| -> io::Result<u64> {
            fs::read_dir(dir)?.try_fold(0, |sum, e| Ok(sum + e?.metadata()?.len()))
        };
        size(&self.files).unwrap_or_default()
    }
}
/// Delete the rows of a file, at every revision except `keep`. Returns the
/// names of their copies.
fn forget(db: &Connection, series: &str, uid: &NodeUid, keep: Option<&str>) -> Result<Vec<String>> {
    Ok(db
        .prepare(
            "DELETE FROM saved WHERE series=?1 AND substr(file,1,length(?2)+1)=?2||':' AND file IS NOT ?3 RETURNING path",
        )?
        .query_map(params![series, uid.to_string(), keep], |r| r.get(0))?
        .collect::<Result<_, _>>()?)
}
/// How many leading blocks fit in `len` bytes, and how long those are.
fn whole_blocks(sizes: &[u64], len: u64) -> (usize, u64) {
    let mut end = 0;
    for (i, size) in sizes.iter().enumerate() {
        if end + size > len {
            return (i, end);
        }
        end += size;
    }
    (sizes.len(), end)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EmptyVault, SCHEMA};

    const SIZES: [u64; 3] = [1000, 1000, 500];

    /// A catalog on disk with one series of two files, and the bytes of one.
    fn setup() -> (tempfile::TempDir, Cloud, Doc, Vec<u8>) {
        let dir = tempfile::tempdir().unwrap();
        let cloud = Cloud::new(&dir.path().join("catalogs.sqlite3"), Arc::new(EmptyVault)).unwrap();
        let docs = ["one", "two"].map(|n| Doc {
            uid: NodeUid::new("v".into(), n.into()),
            name: format!("Harbor {n}.cbz"),
            revision: Some("r1".into()),
            size: Some(2500),
        });
        {
            let db = cloud.db();
            db.execute("INSERT INTO sources(id,label,root) VALUES('s','s','')", [])
                .unwrap();
            db.execute(
                "INSERT INTO series(id,source,name,docs) VALUES('s/f','s','Harbor',?1)",
                [serde_json::to_vec(&docs).unwrap()],
            )
            .unwrap();
        }
        let bytes = (0..2500u32).map(|i| (i % 251) as u8).collect();
        let [doc, _] = docs;
        (dir, cloud, doc, bytes)
    }
    fn source(dir: &Path, bytes: &[u8]) -> RangeStream<String> {
        let path = dir.join("remote");
        fs::write(&path, bytes).unwrap();
        let blocks = FileBlocks::new("r1".to_owned(), path, SIZES.to_vec());
        RangeStream::offline("remote".to_owned(), Arc::new(blocks), 1 << 20)
    }
    fn row(cloud: &Cloud) -> (String, String) {
        cloud
            .db()
            .query_row("SELECT path,state FROM saved", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap()
    }

    #[test]
    fn an_interrupted_download_resumes_at_the_last_whole_block() {
        let (dir, cloud, doc, bytes) = setup();
        cloud.save_files("s/f", &[0]).unwrap();
        let (path, state) = row(&cloud);
        assert_eq!(state, "queued");
        // One block and a half arrived, wrong on purpose: a resumed download
        // that fetched them again would overwrite them.
        fs::create_dir_all(&cloud.files).unwrap();
        fs::write(cloud.file(&format!("{path}.part")), vec![7; 1500]).unwrap();
        let range = source(dir.path(), &bytes);
        let copy = || cloud.copy("s/f", &doc.key(), &path, &range, &doc.uid);
        assert!(copy().unwrap().is_none());
        let saved = fs::read(cloud.file(&path)).unwrap();
        assert!(saved[..1000].iter().all(|b| *b == 7));
        assert_eq!(saved[1000..], bytes[1000..]);
        let list = cloud.downloads().unwrap();
        assert_eq!((&*list[0].state, list[0].done), ("saved", 2500));
        assert_eq!(cloud.titles().unwrap()[0].saved, 1);
        // Removing it leaves nothing behind.
        cloud.unsave_files("s/f", &[0]).unwrap();
        assert!(cloud.downloads().unwrap().is_empty());
        assert_eq!(cloud.saved_bytes(), 0);
    }

    #[test]
    fn stopping_keeps_what_arrived_and_removing_does_not() {
        let (dir, cloud, doc, bytes) = setup();
        cloud.save_files("s/f", &[0]).unwrap();
        let (path, _) = row(&cloud);
        let range = source(dir.path(), &bytes);
        cloud.stop_downloads();
        let copy = || cloud.copy("s/f", &doc.key(), &path, &range, &doc.uid);
        assert!(matches!(copy().unwrap(), Some(Stop::Stopped)));
        cloud.pause.store(false, Ordering::SeqCst);
        cloud.db().execute("DELETE FROM saved", []).unwrap();
        assert!(matches!(copy().unwrap(), Some(Stop::Removed)));
        assert!(!cloud.file(&path).exists());
    }

    #[test]
    fn a_changed_file_keeps_its_old_copy_until_the_new_one_is_complete() {
        let (dir, cloud, mut doc, bytes) = setup();
        cloud.save_files("s/f", &[0]).unwrap();
        let (path, _) = row(&cloud);
        let range = source(dir.path(), &bytes);
        cloud
            .copy("s/f", &doc.key(), &path, &range, &doc.uid)
            .unwrap();
        doc.revision = Some("r2".into());
        cloud
            .change("s/f", |db| {
                db.execute(
                    "UPDATE series SET docs=?1",
                    [serde_json::to_vec(&[&doc]).unwrap()],
                )?;
                Ok(())
            })
            .unwrap();
        assert_eq!(cloud.downloads().unwrap()[0].state, "outdated");
        assert!(cloud.saved_range("s/f", &doc.key()).unwrap().is_none());
        assert!(cloud.saved_older("s/f", &doc).unwrap().is_some());
        cloud.save_files("s/f", &[0]).unwrap();
        assert!(cloud.file(&path).exists());
        let new: String = cloud
            .db()
            .query_row("SELECT path FROM saved WHERE state='queued'", [], |r| {
                r.get(0)
            })
            .unwrap();
        cloud
            .copy("s/f", &doc.key(), &new, &range, &doc.uid)
            .unwrap();
        assert!(!cloud.file(&path).exists() && cloud.file(&new).exists());
        assert_eq!(cloud.downloads().unwrap().len(), 1);
    }

    #[test]
    fn removing_a_source_deletes_its_copies() {
        let (dir, cloud, doc, bytes) = setup();
        cloud.save_files("s/f", &[0]).unwrap();
        let (path, _) = row(&cloud);
        let range = source(dir.path(), &bytes);
        cloud
            .copy("s/f", &doc.key(), &path, &range, &doc.uid)
            .unwrap();
        cloud.remove("s").unwrap();
        assert_eq!(cloud.saved_bytes(), 0);
        assert!(cloud.titles().unwrap().is_empty());
    }

    #[test]
    fn a_catalog_from_0_4_keeps_its_place_and_bookmarks() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("catalogs.sqlite3");
        let mut db = Connection::open(&path).unwrap();
        // The first two steps are the whole schema of 0.4.0.
        SCHEMA.migrate(&mut db).unwrap();
        db.execute_batch(
            "DROP TABLE seen; DROP TABLE finished; DROP TABLE saved; DROP TABLE register; DROP TABLE setting;
             ALTER TABLE sources DROP COLUMN scanned; ALTER TABLE series DROP COLUMN added;
             ALTER TABLE details DROP COLUMN pages; PRAGMA user_version=2;
             INSERT INTO sources VALUES('s','Shelf',NULL,'v~root');
             INSERT INTO series VALUES('s/f','s','Harbor',CAST('[{\"uid\":{\"volume_id\":\"v\",\"link_id\":\"one\"},\"name\":\"Harbor v1.cbz\",\"revision\":\"r2\",\"size\":null}]' AS BLOB));
             INSERT INTO history VALUES('s/f','v~one:r1',12,0,99);
             INSERT INTO marks VALUES('s/f','v~one:r1',4);",
        )
        .unwrap();
        drop(db);
        let cloud = Cloud::new(&path, Arc::new(EmptyVault)).unwrap();
        let title = cloud.titles().unwrap().remove(0);
        assert!(title.started && !title.finished && title.updated == 99);
        // The file was replaced since: its place and bookmark still count.
        let book = cloud.book("s/f").unwrap();
        assert_eq!((book.resume, book.rtl), (Some((0, 12)), false));
        assert_eq!(cloud.marks(&book).unwrap(), [(0, 4)]);
        cloud.mark(&book, 0, 4, false).unwrap();
        assert!(cloud.marks(&book).unwrap().is_empty());
    }
}
