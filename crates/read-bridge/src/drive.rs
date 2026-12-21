use super::*;
use read_drive::{Cloud, Folder, Match, Vault};
use std::sync::mpsc;

#[uniffi::export(callback_interface)]
pub trait SecretStore: Send + Sync {
    fn get(&self, key: String) -> Result<Option<String>>;
    fn set(&self, key: String, value: String) -> Result<()>;
    fn delete(&self, key: String) -> Result<()>;
}
struct Storage(Box<dyn SecretStore>);
impl Vault for Storage {
    fn load(&self, k: &str) -> anyhow::Result<Option<String>> {
        Ok(self.0.get(k.into())?)
    }
    fn put(&self, k: &str, v: &str) -> anyhow::Result<()> {
        Ok(self.0.set(k.into(), v.into())?)
    }
    fn forget(&self, k: &str) -> anyhow::Result<()> {
        Ok(self.0.delete(k.into())?)
    }
}
#[derive(uniffi::Record)]
pub struct SourceRow {
    pub id: String,
    pub name: String,
    pub kind: String,
}
impl From<Folder> for SourceRow {
    fn from(f: Folder) -> Self {
        Self {
            id: f.id,
            name: f.name,
            kind: f.kind,
        }
    }
}
#[derive(uniffi::Record)]
pub struct CloudTitle {
    pub id: String,
    pub source: String,
    pub name: String,
    pub detail: String,
    pub started: bool,
    /// Milliseconds since the epoch of the last saved page, 0 when unread.
    pub updated: i64,
    /// Progress through the files of the series, 0 to 100.
    pub percent: u8,
}
#[derive(uniffi::Record)]
pub struct CloudFrame {
    pub frame: Frame,
    pub actual: Place,
}
#[derive(uniffi::Record)]
pub struct MangaMatch {
    pub id: u64,
    pub title: String,
    pub info: String,
    pub image: String,
}
impl From<Match> for MangaMatch {
    fn from(m: Match) -> Self {
        Self {
            id: m.id,
            title: m.title,
            info: m.info,
            image: m.image,
        }
    }
}
type Job = Box<dyn FnOnce(&mut Cloud) + Send>;

// Runtime::block_on polls its outer future on the calling thread. Android
// coroutine threads can overflow before that future ever yields to Tokio.
// Keep the synchronous FFI but run all Drive work on one owned native stack.
#[derive(uniffi::Object)]
pub struct Drive(mpsc::Sender<Job>);
impl Drive {
    fn start(mut cloud: Cloud) -> Result<Arc<Self>> {
        let (send, jobs) = mpsc::channel::<Job>();
        std::thread::Builder::new()
            .name("read-drive".into())
            .stack_size(read_drive::DRIVE_STACK_BYTES)
            .spawn(move || {
                for job in jobs {
                    job(&mut cloud);
                }
            })
            .map_err(|_| ReadError::Failed {
                detail: "Could not start Drive worker".into(),
            })?;
        Ok(Arc::new(Self(send)))
    }

    fn call<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut Cloud) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let stopped = || ReadError::Failed {
            detail: "Drive worker stopped. Restart Proton Read.".into(),
        };
        let (reply, result) = mpsc::sync_channel(1);
        self.0
            .send(Box::new(move |cloud| {
                let _ = reply.send(work(cloud));
            }))
            .map_err(|_| stopped())?;
        result.recv().map_err(|_| stopped())?
    }
}
#[uniffi::export]
impl Drive {
    #[uniffi::constructor]
    pub fn new(path: String, store: Box<dyn SecretStore>) -> Result<Arc<Self>> {
        Self::start(Cloud::new(path.as_ref(), Arc::new(Storage(store)))?)
    }
    pub fn username(&self) -> Result<String> {
        self.call(move |c| Ok(c.username()))
    }
    pub fn login(&self, user: String, password: String, answer: String) -> Result<String> {
        self.call(move |c| Ok(c.login(&user, &password, &answer)?))
    }
    pub fn cancel(&self) -> Result<()> {
        self.call(move |c| {
            c.cancel();
            Ok(())
        })
    }
    pub fn logout(&self) -> Result<()> {
        self.call(move |c| Ok(c.logout()?))
    }
    pub fn folders(&self, parent: String) -> Result<Vec<SourceRow>> {
        self.call(move |c| {
            Ok(if parent.is_empty() {
                c.roots()?
            } else {
                c.children(&parent)?
            }
            .into_iter()
            .map(Into::into)
            .collect())
        })
    }
    pub fn add_folder(&self, label: String, folder: String) -> Result<u32> {
        self.call(move |c| Ok(c.add_folder(&label, &folder)? as u32))
    }
    pub fn add_link(&self, label: String, url: String, password: String) -> Result<u32> {
        self.call(move |c| Ok(c.add_link(&label, &url, password)? as u32))
    }
    pub fn sources(&self) -> Result<Vec<SourceRow>> {
        self.call(move |c| Ok(c.sources()?.into_iter().map(Into::into).collect()))
    }
    pub fn refresh(&self, id: String) -> Result<u32> {
        self.call(move |c| Ok(c.refresh(&id)? as u32))
    }
    pub fn remove(&self, id: String) -> Result<()> {
        self.call(move |c| Ok(c.remove(&id)?))
    }
    pub fn titles(&self) -> Result<Vec<CloudTitle>> {
        self.call(move |c| {
            Ok(c.titles()?
                .into_iter()
                .map(|t| CloudTitle {
                    id: t.id,
                    name: t.name,
                    source: t.source,
                    detail: t.detail,
                    started: t.started,
                    updated: t.updated,
                    percent: t.percent,
                })
                .collect())
        })
    }
    pub fn search(&self, query: String) -> Result<Vec<MangaMatch>> {
        self.call(move |c| Ok(c.search(&query)?.into_iter().map(Into::into).collect()))
    }
    pub fn matching(&self, id: String) -> Result<Option<MangaMatch>> {
        self.call(move |c| Ok(c.matching(&id)?.map(Into::into)))
    }
    pub fn choose(&self, id: String, selection: Option<MangaMatch>) -> Result<()> {
        self.call(move |c| {
            Ok(c.choose(
                &id,
                selection.map(|m| Match {
                    id: m.id,
                    title: m.title,
                    info: m.info,
                    image: m.image,
                }),
            )?)
        })
    }
    pub fn cover(&self, id: String) -> Result<Vec<u8>> {
        self.call(move |c| {
            let image = c.artwork(&id).unwrap_or_default();
            if !image.is_empty() || id.starts_with("local:") {
                return Ok(image);
            }
            let b = c.book(&id)?;
            Ok(c.cover(&b)?)
        })
    }
    pub fn info(&self, id: String) -> Result<String> {
        self.call(move |c| Ok(c.book(&id)?.info))
    }
    pub fn book(&self, id: String) -> Result<Book> {
        self.call(move |c| {
            let b = c.book(&id)?;
            let (release, page) = b.resume.unwrap_or_default();
            let started = b.resume.is_some();
            // The chapter holding the resume point: the last one starting at or before it.
            let at = b
                .chapters
                .iter()
                .rposition(|&(_, i, p)| (i, p) <= (release, page))
                .filter(|_| started);
            Ok(Book {
                series: b.name,
                resume: Place {
                    release: release as u32,
                    page: page as u32,
                },
                rtl: b.rtl,
                resume_label: if b.resume.is_some() {
                    format!("{} · p. {}", b.docs[release].label(), page + 1)
                } else {
                    String::new()
                },
                volumes: b
                    .docs
                    .iter()
                    .enumerate()
                    .map(|(i, d)| Item {
                        label: d.label(),
                        detail: d.name.clone(),
                        place: Place {
                            release: i as u32,
                            page: 0,
                        },
                        read: started && i < release,
                        current: started && i == release,
                    })
                    .collect(),
                contents: b
                    .chapters
                    .into_iter()
                    .enumerate()
                    .map(|(k, (n, i, p))| Item {
                        label: format!("Chapter {n}"),
                        detail: b.docs[i].name.clone(),
                        place: Place {
                            release: i as u32,
                            page: p as u32,
                        },
                        read: at.is_some_and(|at| k < at),
                        current: at == Some(k),
                    })
                    .collect(),
            })
        })
    }
    pub fn frame(&self, id: String, place: Place) -> Result<CloudFrame> {
        self.call(move |c| {
            let b = c.book(&id)?;
            let i = place.release as usize;
            let s = c.stream(&b, i)?;
            let count = s.release.pages.len() as u32;
            let p = if place.page == u32::MAX {
                count - 1
            } else {
                place.page
            };
            let bytes = s.read(p as usize).map_err(|_| ReadError::Failed {
                detail: "Page unavailable. Check your connection and try again.".into(),
            })?;
            let label = s
                .chapters
                .iter()
                .find(|(_, a, z)| (*a..*z).contains(&(p as usize)))
                .map(|(num, a, z)| format!("Ch. {num} · {} / {}", p as usize + 1 - a, z - a))
                .unwrap_or_else(|| format!("{} / {count}", p + 1));
            let actual = Place { page: p, ..place };
            let previous = if p > 0 {
                Some(Place {
                    page: p - 1,
                    ..place
                })
            } else {
                place.release.checked_sub(1).map(|release| Place {
                    release,
                    page: u32::MAX,
                })
            };
            let next = if p + 1 < count {
                Some(Place {
                    page: p + 1,
                    ..place
                })
            } else {
                let last = s
                    .chapters
                    .last()
                    .and_then(|(n, _, _)| n.parse::<u32>().ok());
                b.docs
                    .iter()
                    .enumerate()
                    .skip(i + 1)
                    .find(|(_, d)| {
                        d.volume().is_some() || last.zip(d.chapter()).is_none_or(|(a, b)| b > a)
                    })
                    .map(|(index, _)| Place {
                        release: index as u32,
                        page: 0,
                    })
            };
            Ok(CloudFrame {
                actual,
                frame: Frame {
                    bytes,
                    label,
                    index: p,
                    count,
                    release_label: b.docs[i].label(),
                    previous,
                    next,
                },
            })
        })
    }
    pub fn remember(&self, id: String, place: Place, rtl: bool) -> Result<()> {
        self.call(move |c| {
            let b = c.book(&id)?;
            Ok(c.save(&b, place.release as usize, place.page, rtl)?)
        })
    }
    pub fn bookmarks(&self, id: String) -> Result<Vec<Item>> {
        self.call(move |c| {
            let b = c.book(&id)?;
            Ok(c.marks(&b)?
                .into_iter()
                .map(|(i, p)| Item {
                    label: format!("{} · p. {}", b.docs[i].label(), p + 1),
                    detail: b.docs[i].name.clone(),
                    place: Place {
                        release: i as u32,
                        page: p,
                    },
                    read: false,
                    current: b.resume == Some((i, p as usize)),
                })
                .collect())
        })
    }
    pub fn set_bookmark(&self, id: String, place: Place, enabled: bool) -> Result<Vec<Item>> {
        let key = id.clone();
        self.call(move |c| {
            let b = c.book(&key)?;
            Ok(c.mark(&b, place.release as usize, place.page, enabled)?)
        })?;
        self.bookmarks(id)
    }
}

#[uniffi::export]
pub fn solved(message: String) -> bool {
    read_drive::verification_message(&message)
}

#[cfg(test)]
mod tests {
    use super::*;
    struct EmptyStore;
    impl SecretStore for EmptyStore {
        fn get(&self, _: String) -> Result<Option<String>> {
            Ok(None)
        }
        fn set(&self, _: String, _: String) -> Result<()> {
            unreachable!()
        }
        fn delete(&self, _: String) -> Result<()> {
            unreachable!()
        }
    }

    #[test]
    fn small_stack_caller_reuses_a_dedicated_drive_worker() {
        let drive = Drive::new(":memory:".into(), Box::new(EmptyStore)).unwrap();
        let worker = drive.call(|_| Ok(std::thread::current().id())).unwrap();
        std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(move || {
                assert_ne!(worker, std::thread::current().id());
                // A signed-out response must leave the worker usable.
                assert!(drive.folders(String::new()).is_err());
                assert!(drive.sources().unwrap().is_empty());
                assert_eq!(
                    worker,
                    drive.call(|_| Ok(std::thread::current().id())).unwrap()
                );
            })
            .unwrap()
            .join()
            .unwrap();
    }
}
