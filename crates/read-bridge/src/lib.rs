use read_app::{Library, Position, Session};
use std::sync::{Arc, Mutex};
uniffi::setup_scaffolding!();

#[derive(Debug, thiserror::Error, uniffi::Error)]
#[error("{detail}")]
pub enum ReadError {
    Failed { detail: String },
}
impl From<anyhow::Error> for ReadError {
    fn from(e: anyhow::Error) -> Self {
        Self::Failed {
            detail: e.to_string(),
        }
    }
}
type Result<T> = std::result::Result<T, ReadError>;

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
    /// Finished before the reading position.
    pub read: bool,
    /// Holds the reading position.
    pub current: bool,
}
#[derive(uniffi::Record)]
pub struct ShelfEntry {
    pub cover: Vec<u8>,
    pub detail: String,
    pub started: bool,
    /// Milliseconds since the epoch of the last saved page, 0 when unread.
    pub updated: i64,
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
}
#[derive(uniffi::Record)]
pub struct Frame {
    pub bytes: Vec<u8>,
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
pub struct Bookshelf(Mutex<Library>);
#[derive(uniffi::Object)]
pub struct Reader {
    library: Arc<Bookshelf>,
    session: Session,
}

impl Bookshelf {
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Library>> {
        self.0.lock().map_err(|_| ReadError::Failed {
            detail: "Please reopen the library".into(),
        })
    }
}
#[uniffi::export]
impl Bookshelf {
    #[uniffi::constructor]
    pub fn new(directory: String) -> Result<Arc<Self>> {
        Ok(Arc::new(Self(Mutex::new(Library::open(directory)?))))
    }
    pub fn series(&self) -> Result<Vec<String>> {
        Ok(self.lock()?.shelf()?)
    }
    pub fn preview(&self, series: String) -> Result<ShelfEntry> {
        let s = self.lock()?.session(&series)?;
        let cover = s
            .read(Position {
                release: 0,
                page: 0,
            })
            .unwrap_or_default();
        let detail = if s.started {
            label(&s, s.resume)
        } else if !s.catalog.chapters.is_empty() {
            format!("{} chapters", s.catalog.chapters.len())
        } else {
            format!("{} files", s.catalog.releases.len())
        };
        Ok(ShelfEntry {
            cover,
            detail,
            started: s.started,
            updated: s.updated,
            added: s.added,
            resume_label: if s.started {
                label(&s, s.resume)
            } else {
                String::new()
            },
            percent: if s.started { s.percent(s.resume) } else { 0 },
        })
    }

    pub fn remove_series(&self, series: String) -> Result<()> {
        Ok(self.lock()?.remove_series(&series)?)
    }

    pub fn import_copy(&self, series: String, filename: String, staged: String) -> Result<()> {
        Ok(self.lock()?.import(&series, &filename, staged.as_ref())?)
    }
    pub fn open(self: Arc<Self>, series: String) -> Result<Arc<Reader>> {
        let session = self.lock()?.session(&series)?;
        Ok(Arc::new(Reader {
            library: self,
            session,
        }))
    }
}

fn release_label(s: &Session, release: usize) -> String {
    let r = &s.catalog.releases[release];
    r.volume
        .map(|n| format!("Volume {n}"))
        .unwrap_or_else(|| r.file.clone())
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

#[uniffi::export]
impl Reader {
    pub fn bookmarks(&self) -> Result<Vec<Item>> {
        let s = &self.session;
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
            })
            .collect())
    }

    pub fn set_bookmark(&self, place: Place, enabled: bool) -> Result<Vec<Item>> {
        self.library
            .lock()?
            .set_bookmark(&self.session, place.into(), enabled)?;
        self.bookmarks()
    }

    pub fn book(&self) -> Book {
        let s = &self.session;
        let c = &s.catalog;
        let at = if s.started { s.chapter(s.resume) } else { None };
        let contents = c
            .chapters
            .iter()
            .enumerate()
            .map(|(i, ch)| {
                let v = &ch.versions[0];
                let source = c.releases[v.release]
                    .volume
                    .map(|n| format!("Volume {n}"))
                    .unwrap_or("Individual".into());
                Item {
                    label: format!("Chapter {}", ch.number),
                    detail: format!("{source} · {} images", v.end - v.start),
                    place: Place {
                        release: v.release as u32,
                        page: v.start as u32,
                    },
                    read: at.is_some_and(|at| i < at),
                    current: at == Some(i),
                }
            })
            .collect();
        let volumes = c
            .releases
            .iter()
            .enumerate()
            .map(|(i, r)| Item {
                read: at.is_some_and(|at| {
                    let mine = c
                        .chapters
                        .iter()
                        .enumerate()
                        .filter(|(_, ch)| ch.versions.iter().any(|v| v.release == i));
                    let mut any = false;
                    let all = mine.into_iter().all(|(j, _)| {
                        any = true;
                        j < at
                    });
                    any && all && s.resume.release != i
                }),
                current: s.started && s.resume.release == i,
                label: release_label(s, i),
                detail: if c.unresolved.contains(&i) {
                    format!("Unassigned · {}", r.file)
                } else {
                    r.file.clone()
                },
                place: Place {
                    release: i as u32,
                    page: 0,
                },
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
        }
    }
    pub fn frame(&self, place: Place) -> Result<Frame> {
        let s = &self.session;
        let p = place.into();
        let bytes = s.read(p)?;
        let label = label(s, p);
        Ok(Frame {
            bytes,
            label,
            index: p.page as u32,
            count: s.pages(p.release) as u32,
            release_label: release_label(s, p.release),
            previous: s.turn(p, false).map(Into::into),
            next: s.turn(p, true).map(Into::into),
        })
    }
    pub fn remember(&self, place: Place, rtl: bool) -> Result<()> {
        Ok(self
            .library
            .lock()?
            .save(&self.session, place.into(), rtl)?)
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
