use read_app::{Library, Position, Session};
use std::sync::{Arc, Mutex, PoisonError, RwLock};
uniffi::setup_scaffolding!();

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum ReadError {
    #[error("{detail}")]
    Failed { detail: String },
    /// A PDF in Drive, which can only be opened from an offline copy.
    #[error("{detail}")]
    Unsaved { detail: String },
}
impl From<anyhow::Error> for ReadError {
    fn from(e: anyhow::Error) -> Self {
        Self::Failed {
            detail: e.to_string(),
        }
    }
}
type Result<T> = std::result::Result<T, ReadError>;

/// Counts the pages of a PDF. Drawing them is the platform's job, so counting
/// them is too. Fails with a message for the reader if the file is locked.
#[uniffi::export(callback_interface)]
pub trait PdfPages: Send + Sync {
    fn count(&self, path: String) -> Result<u32>;
}

/// The series a file probably belongs to, going by its name.
#[uniffi::export]
pub fn series_name(filename: String) -> String {
    read_core::Release::series_name(&filename)
}
/// Whether a file has the name of an archive or PDF this app opens.
#[uniffi::export]
pub fn is_readable(filename: String) -> bool {
    read_core::Release::is_readable(&filename)
}

#[derive(Clone, Copy, uniffi::Record)]
pub struct Place {
    pub release: u32,
    pub page: u32,
}
impl From<Position> for Place {
    fn from(p: Position) -> Self {
        Self {
            release: p.release as u32,
            page: p.page as u32,
        }
    }
}
impl From<Place> for Position {
    fn from(p: Place) -> Self {
        Self {
            release: p.release as usize,
            page: p.page as usize,
        }
    }
}

#[derive(uniffi::Record)]
pub struct Item {
    pub label: String,
    pub detail: String,
    pub place: Place,
    /// Finished before the reading position, or marked so by hand.
    pub read: bool,
    /// Holds the reading position.
    pub current: bool,
    /// The volume a chapter is in, empty for a loose one.
    pub group: String,
    /// What to pass to `mark` to change `read`.
    pub keys: Vec<String>,
}
#[derive(uniffi::Record)]
pub struct ShelfEntry {
    pub detail: String,
    pub started: bool,
    /// Milliseconds since the epoch of the last saved page, 0 when unread.
    pub updated: i64,
    /// Read to the end, or marked so.
    pub finished: bool,
    /// Larger is more recently added.
    pub added: i64,
    /// The saved place, empty when unread.
    pub resume_label: String,
    /// Progress through the series, 0 to 100.
    pub percent: u8,
}
#[derive(uniffi::Record)]
pub struct Book {
    pub series: String,
    pub contents: Vec<Item>,
    pub resume_label: String,
    pub volumes: Vec<Item>,
    pub resume: Place,
    pub rtl: bool,
    pub finished: bool,
}
#[derive(uniffi::Record)]
pub struct Frame {
    /// The encoded image, empty for a page of a PDF.
    pub bytes: Vec<u8>,
    /// The PDF to draw page `index` from.
    pub pdf: Option<String>,
    pub label: String,
    /// Zero-based page within the release.
    pub index: u32,
    /// Pages in the release.
    pub count: u32,
    /// "Volume 3", or the filename of a release without a volume number.
    pub release_label: String,
    pub previous: Option<Place>,
    pub next: Option<Place>,
}

#[derive(uniffi::Object)]
pub struct Bookshelf {
    library: Mutex<Library>,
    pdf: Box<dyn PdfPages>,
}
#[derive(uniffi::Object)]
pub struct Reader {
    library: Arc<Bookshelf>,
    session: RwLock<Arc<Session>>,
}

impl Bookshelf {
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Library>> {
        self.library.lock().map_err(|_| ReadError::Failed {
            detail: "Please reopen the library".into(),
        })
    }
}
#[uniffi::export]
impl Bookshelf {
    #[uniffi::constructor]
    pub fn new(directory: String, pdf: Box<dyn PdfPages>) -> Result<Arc<Self>> {
        Ok(Arc::new(Self {
            library: Mutex::new(Library::open(directory)?),
            pdf,
        }))
    }
    pub fn series(&self) -> Result<Vec<String>> {
        Ok(self.lock()?.shelf()?)
    }
    pub fn preview(&self, series: String) -> Result<ShelfEntry> {
        let s = self.lock()?.session(&series)?;
        let detail = if s.started {
            label(&s, s.resume)
        } else if !s.catalog.chapters.is_empty() {
            count(s.catalog.chapters.len(), "chapter")
        } else {
            count(s.catalog.releases.len(), "file")
        };
        Ok(ShelfEntry {
            detail,
            started: s.started,
            finished: s.finished,
            updated: s.updated,
            added: s.added,
            resume_label: if s.started {
                label(&s, s.resume)
            } else {
                String::new()
            },
            percent: if s.finished {
                100
            } else if s.started {
                s.percent(s.resume)
            } else {
                0
            },
        })
    }
    /// The first page, which stands in for a cover.
    pub fn cover(&self, series: String) -> Result<Frame> {
        let s = self.lock()?.session(&series)?;
        frame(
            &s,
            Position {
                release: 0,
                page: 0,
            },
        )
    }

    pub fn remove_series(&self, series: String) -> Result<()> {
        Ok(self.lock()?.remove_series(&series)?)
    }

    pub fn import_copy(&self, series: String, filename: String, staged: String) -> Result<()> {
        let pages = if read_core::Release::is_pdf(&filename) {
            self.pdf.count(staged.clone())? as usize
        } else {
            0
        };
        Ok(self
            .lock()?
            .import(&series, &filename, staged.as_ref(), pages)?)
    }
    /// Mark a whole series read, or unread again, which forgets its place.
    pub fn mark_series(&self, series: String, read: bool) -> Result<()> {
        Ok(self.lock()?.mark_series(&series, read)?)
    }
    pub fn open(self: Arc<Self>, series: String) -> Result<Arc<Reader>> {
        let session = self.lock()?.session(&series)?;
        Ok(Arc::new(Reader {
            library: self,
            session: RwLock::new(Arc::new(session)),
        }))
    }
}

fn release_label(s: &Session, release: usize) -> String {
    let r = &s.catalog.releases[release];
    r.volume
        .map(|n| format!("Volume {n}"))
        .unwrap_or_else(|| r.file.clone())
}

/// "1 page", "7 pages".
fn count(n: usize, noun: &str) -> String {
    format!("{n} {noun}{}", if n == 1 { "" } else { "s" })
}

fn label(s: &Session, p: Position) -> String {
    let r = &s.catalog.releases[p.release];
    if let Some(i) = s.chapter(p) {
        let ch = &s.catalog.chapters[i];
        let span = ch.versions.iter().find(|v| v.release == p.release).unwrap();
        format!(
            "Ch. {} · {} / {}",
            ch.number,
            p.page - span.start + 1,
            span.end - span.start
        )
    } else {
        format!("{} / {}", p.page + 1, r.pages.len())
    }
}

fn frame(s: &Session, p: Position) -> Result<Frame> {
    Ok(Frame {
        bytes: s.read(p)?,
        pdf: s.pdf(p.release).map(|p| p.to_string_lossy().into_owned()),
        label: label(s, p),
        index: p.page as u32,
        count: s.pages(p.release) as u32,
        release_label: release_label(s, p.release),
        previous: s.turn(p, false).map(Into::into),
        next: s.turn(p, true).map(Into::into),
    })
}

fn book(s: &Session) -> Book {
    let c = &s.catalog;
    let at = if s.started { s.chapter(s.resume) } else { None };
    let contents = c
        .chapters
        .iter()
        .enumerate()
        .map(|(i, ch)| {
            let v = &ch.versions[0];
            let group = c.releases[v.release]
                .volume
                .map(|n| format!("Volume {n}"))
                .unwrap_or_default();
            Item {
                label: format!("Chapter {}", ch.number),
                detail: count(v.end - v.start, "page"),
                place: Place {
                    release: v.release as u32,
                    page: v.start as u32,
                },
                read: s.chapter_read(i),
                current: at == Some(i),
                group,
                keys: vec![read_app::chapter_key(&ch.number)],
            }
        })
        .collect();
    let volumes = c
        .releases
        .iter()
        .enumerate()
        .map(|(i, r)| Item {
            read: s.release_read(i),
            current: s.started && s.resume.release == i,
            label: release_label(s, i),
            detail: if c.unresolved.contains(&i) && !r.pdf {
                format!("Unassigned · {}", r.file)
            } else {
                r.file.clone()
            },
            place: Place {
                release: i as u32,
                page: 0,
            },
            group: String::new(),
            keys: s.release_keys(i),
        })
        .collect();
    Book {
        series: s.series.clone(),
        contents,
        volumes,
        resume: s.resume.into(),
        resume_label: if s.started {
            label(s, s.resume)
        } else {
            String::new()
        },
        rtl: s.rtl,
        finished: s.finished,
    }
}

impl Reader {
    fn session(&self) -> Arc<Session> {
        self.session
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

#[uniffi::export]
impl Reader {
    pub fn bookmarks(&self) -> Result<Vec<Item>> {
        let s = &self.session();
        Ok(self
            .library
            .lock()?
            .bookmarks(s)?
            .into_iter()
            .map(|p| Item {
                label: label(s, p),
                detail: s.catalog.releases[p.release].file.clone(),
                place: p.into(),
                read: false,
                current: p == s.resume,
                group: String::new(),
                keys: vec![],
            })
            .collect())
    }

    pub fn set_bookmark(&self, place: Place, enabled: bool) -> Result<Vec<Item>> {
        self.library
            .lock()?
            .set_bookmark(&self.session(), place.into(), enabled)?;
        self.bookmarks()
    }

    /// The book as it is stored now: places and marks saved since it was
    /// opened are in it.
    pub fn book(&self) -> Result<Book> {
        let series = self.session().series.clone();
        let session = Arc::new(self.library.lock()?.session(&series)?);
        *self.session.write().unwrap_or_else(PoisonError::into_inner) = session.clone();
        Ok(book(&session))
    }
    /// Mark chapters or files read or unread, by the keys of their items.
    pub fn mark(&self, keys: Vec<String>, read: bool) -> Result<Book> {
        let series = self.session().series.clone();
        self.library.lock()?.mark_items(&series, &keys, read)?;
        self.book()
    }
    pub fn frame(&self, place: Place) -> Result<Frame> {
        frame(&self.session(), place.into())
    }
    pub fn remember(&self, place: Place, rtl: bool) -> Result<()> {
        Ok(self
            .library
            .lock()?
            .save(&self.session(), place.into(), rtl)?)
    }
}

mod drive;

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_narl_protonread_DriveRuntime_initTls(
    mut env: jni::JNIEnv<'_>,
    _object: jni::objects::JObject<'_>,
    context: jni::objects::JObject<'_>,
) -> jni::sys::jboolean {
    rustls_platform_verifier::android::init_with_env(&mut env, context)
        .is_ok()
        .into()
}

#[cfg(all(target_os = "android", debug_assertions))]
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_narl_protonread_DriveTlsCheck_probe(
    env: jni::JNIEnv<'_>,
    _object: jni::objects::JObject<'_>,
) -> jni::sys::jstring {
    env.new_string(read_drive::probe_drive_tls())
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}
