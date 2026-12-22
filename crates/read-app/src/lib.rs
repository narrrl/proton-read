//! Private, immutable imports. One catalog per user-named series.
use anyhow::{Context, Result, ensure};
use proton_base_rs::{
    Schema, Step,
    rusqlite::{Connection, OptionalExtension, params},
};
use read_core::{Catalog, Release, ZipArchive};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom},
    os::unix::fs::FileExt,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
};

const SCHEMA:Schema=Schema::new(&[Step::Sql("
CREATE TABLE archive(
 id INTEGER PRIMARY KEY AUTOINCREMENT, series TEXT NOT NULL, file TEXT NOT NULL,
 manifest BLOB NOT NULL, UNIQUE(series,file));
CREATE TABLE progress(
 series TEXT PRIMARY KEY, file TEXT NOT NULL, page INTEGER NOT NULL, rtl INTEGER NOT NULL,
 updated INTEGER NOT NULL, FOREIGN KEY(series,file) REFERENCES archive(series,file) ON DELETE CASCADE);
"), Step::Sql("
CREATE TABLE bookmark(
 archive_id INTEGER NOT NULL REFERENCES archive(id) ON DELETE CASCADE,
 page INTEGER NOT NULL CHECK(page>=0), PRIMARY KEY(archive_id,page));
CREATE TABLE pending_delete(id INTEGER PRIMARY KEY);
"), Step::Sql("
ALTER TABLE archive ADD COLUMN added INTEGER NOT NULL DEFAULT 0;
CREATE TABLE seen(series TEXT NOT NULL, item TEXT NOT NULL, read INTEGER NOT NULL, PRIMARY KEY(series,item));
CREATE TABLE finished(series TEXT PRIMARY KEY);
")]).application_id(0x50524431);

pub struct Library {
    db: Connection,
    root: PathBuf,
}
pub struct Session {
    pub catalog: Catalog,
    pub series: String,
    pub resume: Position,
    pub rtl: bool,
    pub started: bool,
    /// Milliseconds since the epoch of the last saved page, 0 when unread.
    pub updated: i64,
    /// When the newest archive was imported, in milliseconds since the epoch.
    /// Imports from before 0.5 carry their archive ID instead: a small number
    /// that still sorts in import order.
    pub added: i64,
    /// Read to the end, or marked so.
    pub finished: bool,
    /// Chapters and files marked read or unread by hand, by item key.
    seen: HashMap<String, bool>,
    ids: Vec<i64>,
    files: Vec<PathBuf>,
    /// Archives already opened, so a page turn does not parse the directory.
    open: Mutex<HashMap<usize, ZipArchive<SharedFile>>>,
}

/// A file read by offset, so copies of an open archive do not share a cursor.
#[derive(Clone)]
struct SharedFile {
    file: Arc<File>,
    len: u64,
    pos: u64,
}
impl SharedFile {
    fn open(path: &Path) -> io::Result<Self> {
        let file = File::open(path)?;
        Ok(Self {
            len: file.metadata()?.len(),
            file: Arc::new(file),
            pos: 0,
        })
    }
}
impl Read for SharedFile {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let n = self.file.read_at(out, self.pos)?;
        self.pos += n as u64;
        Ok(n)
    }
}
impl Seek for SharedFile {
    fn seek(&mut self, how: SeekFrom) -> io::Result<u64> {
        self.pos = match how {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::End(n) => self.len.checked_add_signed(n),
            SeekFrom::Current(n) => self.pos.checked_add_signed(n),
        }
        .ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.pos)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Position {
    pub release: usize,
    pub page: usize,
}

impl Library {
    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        let root = root.as_ref().to_path_buf();
        fs::create_dir_all(&root)?;
        let mut db = Connection::open(root.join("library.sqlite3"))?;
        db.pragma_update(None, "foreign_keys", true)?;
        SCHEMA.migrate(&mut db)?;
        let library = Self { db, root };
        library.cleanup()?;
        Ok(library)
    }

    // A committed removal can be interrupted between updating SQLite and unlinking
    // its copies. Only retire numeric IDs allocated by this library, never source paths.
    fn cleanup(&self) -> Result<()> {
        let mut stmt = self.db.prepare("SELECT id FROM pending_delete")?;
        let ids = stmt
            .query_map([], |r| r.get::<_, i64>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        for id in ids {
            match fs::remove_file(self.root.join(format!("{id}.cbz"))) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => continue, // Retry next time the library opens.
            }
            self.db
                .execute("DELETE FROM pending_delete WHERE id=?1", [id])?;
        }
        Ok(())
    }

    pub fn remove_series(&mut self, series: &str) -> Result<()> {
        let tx = self.db.transaction()?;
        tx.execute(
            "INSERT INTO pending_delete SELECT id FROM archive WHERE series=?1",
            [series],
        )?;
        for sql in [
            "DELETE FROM archive WHERE series=?1",
            "DELETE FROM seen WHERE series=?1",
            "DELETE FROM finished WHERE series=?1",
        ] {
            tx.execute(sql, [series])?;
        }
        tx.commit()?;
        self.cleanup()
    }

    /// Mark a whole series read, or unread again: that also forgets its place.
    /// Bookmarks stay either way.
    pub fn mark_series(&mut self, series: &str, read: bool) -> Result<()> {
        let tx = self.db.transaction()?;
        tx.execute("DELETE FROM seen WHERE series=?1", [series])?;
        if read {
            tx.execute("INSERT OR IGNORE INTO finished VALUES(?1)", [series])?;
        } else {
            tx.execute("DELETE FROM finished WHERE series=?1", [series])?;
            tx.execute("DELETE FROM progress WHERE series=?1", [series])?;
        }
        Ok(tx.commit()?)
    }

    /// Mark chapters ([`chapter_key`]) or files ([`file_key`]) read or unread.
    pub fn mark_items(&mut self, series: &str, items: &[String], read: bool) -> Result<()> {
        let tx = self.db.transaction()?;
        for item in items {
            tx.execute(
                "INSERT OR REPLACE INTO seen VALUES(?1,?2,?3)",
                params![series, item, read],
            )?;
        }
        Ok(tx.commit()?)
    }

    pub fn bookmarks(&self, s: &Session) -> Result<Vec<Position>> {
        let mut stmt=self.db.prepare("SELECT b.archive_id,b.page FROM bookmark b JOIN archive a ON a.id=b.archive_id WHERE a.series=?1")?;
        let mut rows = stmt.query([&s.series])?;
        let mut marks = Vec::new();
        while let Some(row) = rows.next()? {
            let id: i64 = row.get(0)?;
            if let Some(release) = s.ids.iter().position(|v| *v == id) {
                let page = row.get::<_, u32>(1)? as usize;
                let pos = Position { release, page };
                s.checked(pos)?;
                marks.push(pos);
            }
        }
        marks.sort_by_key(|&p| (s.chapter(p).unwrap_or(usize::MAX), p.release, p.page));
        Ok(marks)
    }

    pub fn set_bookmark(&self, s: &Session, p: Position, enabled: bool) -> Result<()> {
        s.checked(p)?;
        let sql = if enabled {
            "INSERT INTO bookmark(archive_id,page) VALUES(?1,?2) ON CONFLICT DO NOTHING"
        } else {
            "DELETE FROM bookmark WHERE archive_id=?1 AND page=?2"
        };
        self.db
            .execute(sql, params![s.ids[p.release], p.page as u32])?;
        Ok(())
    }

    pub fn shelf(&self) -> Result<Vec<String>> {
        let mut stmt=self.db.prepare("SELECT DISTINCT a.series FROM archive a LEFT JOIN progress p USING(series) ORDER BY p.updated DESC,a.series COLLATE NOCASE")?;
        Ok(stmt
            .query_map([], |row| row.get(0))?
            .collect::<Result<Vec<_>, _>>()?)
    }

    /// The caller stages a private copy on the same filesystem and cleans it up.
    /// No user-selected source file is renamed, overwritten or removed. For a
    /// PDF the caller also counts the pages, since only the platform reads it.
    pub fn import(
        &mut self,
        series: &str,
        name: &str,
        staged: &Path,
        pdf_pages: usize,
    ) -> Result<()> {
        let series = series.trim();
        ensure!(
            !series.is_empty() && !name.trim().is_empty(),
            "Enter a series name and choose an archive"
        );
        let archive = if Release::is_pdf(name) {
            Release::pdf(name.to_owned(), pdf_pages)?
        } else {
            Release::inspect(name.to_owned(), File::open(staged)?)?
        };
        let manifest = serde_json::to_vec(&archive)?;
        let tx = self.db.transaction()?;
        ensure!(
            tx.execute(
                "INSERT OR IGNORE INTO archive(series,file,manifest,added) VALUES(?1,?2,?3,unixepoch('subsec')*1000)",
                params![series, name, manifest]
            )? == 1,
            "Already imported under this filename"
        );
        let dest = self.root.join(format!("{}.cbz", tx.last_insert_rowid()));
        // There is something new to read again.
        tx.execute("DELETE FROM finished WHERE series=?1", [series])?;
        // The DB owns the ID. An interrupted, uncommitted import may have left this ID on disk.
        if dest.exists() {
            fs::remove_file(&dest)?
        }
        if let Err(e) = keep(staged, &dest).and_then(|()| Ok(tx.commit()?)) {
            let _ = fs::remove_file(dest);
            return Err(e);
        }
        Ok(())
    }

    pub fn session(&self, series: &str) -> Result<Session> {
        let mut stmt = self
            .db
            .prepare("SELECT id,manifest,added FROM archive WHERE series=?1")?;
        let mut rows = stmt.query([series])?;
        let mut releases = vec![];
        let mut added = 0;
        let mut archive_ids = HashMap::new();
        while let Some(row) = rows.next()? {
            let r: Release = serde_json::from_slice(row.get_ref(1)?.as_blob()?)?;
            let id: i64 = row.get(0)?;
            added = added.max(id).max(row.get(2)?);
            archive_ids.insert(r.file.clone(), id);
            releases.push(r);
        }
        ensure!(!releases.is_empty(), "Unknown series");
        let catalog = Catalog::build(releases);
        let ids: Vec<i64> = catalog
            .releases
            .iter()
            .map(|r| archive_ids[&r.file])
            .collect();
        let last: Option<(String, u32, bool, i64)> = self
            .db
            .query_row(
                "SELECT file,page,rtl,updated FROM progress WHERE series=?1",
                [series],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        let finished = self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM finished WHERE series=?1)",
            [series],
            |r| r.get(0),
        )?;
        let seen = self
            .db
            .prepare("SELECT item,read FROM seen WHERE series=?1")?
            .query_map([series], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?;
        let mut resume = catalog
            .chapters
            .first()
            .map(|c| Position {
                release: c.versions[0].release,
                page: c.versions[0].start,
            })
            .unwrap_or(Position {
                release: 0,
                page: 0,
            });
        let files = ids
            .iter()
            .map(|id| self.root.join(format!("{id}.cbz")))
            .collect();
        let started = last.is_some();
        let mut rtl = true;
        let mut updated = 0;
        if let Some((file, page, dir, time)) = last {
            let page = page as usize;
            rtl = dir;
            updated = time;
            if let Some(release) = catalog
                .releases
                .iter()
                .position(|r| r.file == file && page < r.pages.len())
            {
                resume = Position { release, page };
            }
        }
        Ok(Session {
            catalog,
            series: series.into(),
            files,
            ids,
            started,
            resume,
            rtl,
            updated,
            added,
            finished,
            seen,
            open: Mutex::default(),
        })
    }

    pub fn save(&self, session: &Session, pos: Position, rtl: bool) -> Result<()> {
        let r = session.checked(pos)?;
        ensure!(
            self.db.query_row(
                "SELECT EXISTS(SELECT 1 FROM archive WHERE id=?1)",
                [session.ids[pos.release]],
                |r| r.get::<_, bool>(0)
            )?,
            "Archive removed"
        );
        self.db.execute("INSERT INTO progress VALUES(?1,?2,?3,?4,unixepoch('subsec')*1000)
        ON CONFLICT(series) DO UPDATE SET file=excluded.file,page=excluded.page,rtl=excluded.rtl,updated=excluded.updated",
        params![session.series,r.file,pos.page as u32,rtl])?;
        if session.is_last(pos) {
            self.db.execute(
                "INSERT OR IGNORE INTO finished VALUES(?1)",
                [&session.series],
            )?;
        }
        Ok(())
    }
}

/// How a chapter is named in the read marks.
pub fn chapter_key(number: &str) -> String {
    format!("c:{number}")
}
/// How a file is named in the read marks.
pub fn file_key(file: &str) -> String {
    format!("f:{file}")
}

impl Session {
    fn checked(&self, pos: Position) -> Result<&Release> {
        self.catalog
            .releases
            .get(pos.release)
            .filter(|r| pos.page < r.pages.len())
            .context("Unknown page")
    }
    /// The bytes of one page. Empty for a PDF, whose pages the platform draws
    /// from [`Self::pdf`].
    pub fn read(&self, pos: Position) -> Result<Vec<u8>> {
        let release = self.checked(pos)?;
        if release.pdf {
            return Ok(vec![]);
        }
        let known = self.archives().get(&pos.release).cloned();
        let mut archive = match known {
            Some(archive) => archive,
            None => {
                let archive = ZipArchive::new(SharedFile::open(&self.files[pos.release])?)?;
                self.archives().insert(pos.release, archive.clone());
                archive
            }
        };
        release.page_from(&mut archive, pos.page)
    }
    fn archives(&self) -> std::sync::MutexGuard<'_, HashMap<usize, ZipArchive<SharedFile>>> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// Where a PDF release is stored, or `None` for an archive.
    pub fn pdf(&self, release: usize) -> Option<&Path> {
        self.catalog.releases.get(release)?.pdf.then_some(())?;
        Some(&self.files[release])
    }
    /// The last page there is to read.
    fn is_last(&self, p: Position) -> bool {
        match (self.chapter(p), self.catalog.chapters.last()) {
            (Some(i), Some(last)) => {
                i + 1 == self.catalog.chapters.len()
                    && last
                        .versions
                        .iter()
                        .any(|v| v.release == p.release && v.end == p.page + 1)
            }
            _ => {
                p.release + 1 == self.catalog.releases.len() && p.page + 1 == self.pages(p.release)
            }
        }
    }
    /// Whether a chapter counts as read: as marked by hand, or because the
    /// series is finished or the saved place is past it.
    pub fn chapter_read(&self, i: usize) -> bool {
        let number = &self.catalog.chapters[i].number;
        if let Some(read) = self.seen.get(&chapter_key(number)) {
            return *read;
        }
        self.finished || (self.started && self.chapter(self.resume).is_some_and(|at| i < at))
    }
    /// Whether a file counts as read. One with known chapters is read once all
    /// of them are.
    pub fn release_read(&self, i: usize) -> bool {
        if let Some(read) = self.seen.get(&file_key(&self.catalog.releases[i].file)) {
            return *read;
        }
        let mut chapters = (0..self.catalog.chapters.len())
            .filter(|&c| {
                let versions = &self.catalog.chapters[c].versions;
                versions.iter().any(|v| v.release == i)
            })
            .peekable();
        if self.finished {
            true
        } else if chapters.peek().is_some() {
            chapters.all(|c| self.chapter_read(c))
        } else {
            self.started && self.chapter(self.resume).is_none() && i < self.resume.release
        }
    }
    /// The read marks that make up one file: its own, and its chapters'.
    pub fn release_keys(&self, i: usize) -> Vec<String> {
        let mut keys = vec![file_key(&self.catalog.releases[i].file)];
        for chapter in &self.catalog.chapters {
            if chapter.versions.iter().any(|v| v.release == i) {
                keys.push(chapter_key(&chapter.number));
            }
        }
        keys
    }
    /// How far through the series a position is, from 0 to 100.
    ///
    /// Chapters count in reading order when the catalog knows them, otherwise
    /// releases do. The page inside the current chapter or release adds the
    /// fraction, so a long volume still moves the bar.
    pub fn percent(&self, p: Position) -> u8 {
        let Ok(r) = self.checked(p) else { return 0 };
        let (done, total, part) = match self.chapter(p) {
            Some(i) => {
                let ch = &self.catalog.chapters[i];
                let v = ch
                    .versions
                    .iter()
                    .find(|v| v.release == p.release)
                    .unwrap_or(&ch.versions[0]);
                let len = (v.end - v.start).max(1);
                (
                    i,
                    self.catalog.chapters.len(),
                    (p.page.saturating_sub(v.start) + 1) as f64 / len as f64,
                )
            }
            None => (
                p.release,
                self.catalog.releases.len(),
                (p.page + 1) as f64 / r.pages.len().max(1) as f64,
            ),
        };
        ((done as f64 + part) * 100.0 / total.max(1) as f64)
            .round()
            .clamp(0.0, 100.0) as u8
    }
    /// The page count of a release, 0 for an unknown release.
    pub fn pages(&self, release: usize) -> usize {
        self.catalog
            .releases
            .get(release)
            .map_or(0, |r| r.pages.len())
    }
    pub fn chapter(&self, p: Position) -> Option<usize> {
        self.catalog.chapters.iter().position(|c| {
            c.versions
                .iter()
                .any(|v| v.release == p.release && (v.start..v.end).contains(&p.page))
        })
    }
    pub fn turn(&self, p: Position, forward: bool) -> Option<Position> {
        let r = self.checked(p).ok()?;
        let candidate = p
            .page
            .checked_add_signed(if forward { 1 } else { -1 })
            .filter(|&n| n < r.pages.len())
            .map(|page| Position { page, ..p });
        let Some(i) = self.chapter(p) else {
            return candidate;
        };
        if let Some(next) = candidate
            && self.chapter(next) == Some(i)
        {
            return Some(next);
        }
        let j = i.checked_add_signed(if forward { 1 } else { -1 })?;
        let next = self.catalog.chapters.get(j)?;
        let number = |n: &str| {
            n.split(|c: char| !c.is_ascii_digit())
                .next()?
                .parse::<u32>()
                .ok()
        };
        let a = number(&self.catalog.chapters[i].number)?;
        let b = number(&next.number)?;
        if self
            .catalog
            .gaps
            .iter()
            .any(|&(lo, hi)| a.min(b) < lo && a.max(b) > hi)
        {
            return None;
        }
        let v = next
            .versions
            .iter()
            .find(|v| v.release == p.release)
            .unwrap_or(&next.versions[0]);
        Some(Position {
            release: v.release,
            page: if forward { v.start } else { v.end - 1 },
        })
    }
}

/// Put a second name on the staged file, which costs nothing. Android forbids
/// apps to link, and other file systems cannot, so copy there.
fn keep(staged: &Path, dest: &Path) -> Result<()> {
    if fs::hard_link(staged, dest).is_err() {
        fs::copy(staged, dest)?;
    }
    Ok(())
}
