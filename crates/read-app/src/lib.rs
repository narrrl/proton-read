//! Private, immutable imports. One catalog per user-named series.
use anyhow::{Context, Result, ensure};
use proton_base_rs::{
    Schema, Step,
    rusqlite::{Connection, OptionalExtension, params},
};
use read_core::{Catalog, Release};
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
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
    /// The newest archive ID of the series: larger means more recently added.
    pub added: i64,
    ids: Vec<i64>,
    files: Vec<PathBuf>,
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
        tx.execute("DELETE FROM archive WHERE series=?1", [series])?;
        tx.commit()?;
        self.cleanup()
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
    /// No user-selected source file is renamed, overwritten or removed.
    pub fn import(&mut self, series: &str, name: &str, staged: &Path) -> Result<()> {
        let series = series.trim();
        ensure!(
            !series.is_empty() && !name.trim().is_empty(),
            "Enter a series name and choose an archive"
        );
        let archive = Release::inspect(name.to_owned(), File::open(staged)?)?;
        let manifest = serde_json::to_vec(&archive)?;
        let tx = self.db.transaction()?;
        ensure!(
            tx.execute(
                "INSERT OR IGNORE INTO archive(series,file,manifest) VALUES(?1,?2,?3)",
                params![series, name, manifest]
            )? == 1,
            "Already imported under this filename"
        );
        let dest = self.root.join(format!("{}.cbz", tx.last_insert_rowid()));
        // The DB owns the ID. An interrupted, uncommitted import may have left this ID on disk.
        if dest.exists() {
            fs::remove_file(&dest)?
        }
        fs::hard_link(staged, &dest)?;
        if let Err(e) = tx.commit() {
            let _ = fs::remove_file(dest);
            return Err(e.into());
        }
        Ok(())
    }

    pub fn session(&self, series: &str) -> Result<Session> {
        let mut stmt = self
            .db
            .prepare("SELECT id,manifest FROM archive WHERE series=?1")?;
        let mut rows = stmt.query([series])?;
        let mut releases = vec![];
        let mut archive_ids = std::collections::HashMap::new();
        while let Some(row) = rows.next()? {
            let r: Release = serde_json::from_slice(row.get_ref(1)?.as_blob()?)?;
            let id: i64 = row.get(0)?;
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
        let added = ids.iter().copied().max().unwrap_or_default();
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
        Ok(())
    }
}

impl Session {
    fn checked(&self, pos: Position) -> Result<&Release> {
        self.catalog
            .releases
            .get(pos.release)
            .filter(|r| pos.page < r.pages.len())
            .context("Unknown page")
    }
    pub fn read(&self, pos: Position) -> Result<Vec<u8>> {
        self.checked(pos)?
            .read_page(File::open(&self.files[pos.release])?, pos.page)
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
