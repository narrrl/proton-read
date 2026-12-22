use super::*;
use read_drive::{Cloud, Folder, Match, Vault};
use std::sync::mpsc;
use std::sync::mpsc::Receiver;

#[uniffi::export(callback_interface)]
pub trait SecretStore: Send + Sync {
    fn get(&self, key: String) -> Result<Option<String>>;
    fn set(&self, key: String, value: String) -> Result<()>;
    fn delete(&self, key: String) -> Result<()>;
}
struct Secrets(Box<dyn SecretStore>);
impl Vault for Secrets {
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
    /// Progress through the series, 0 to 100.
    pub percent: u8,
    /// Read to the end, or marked so.
    pub finished: bool,
    /// Milliseconds since the epoch when the series last gained a file.
    pub added: i64,
    pub files: u32,
    /// Files with an offline copy.
    pub saved: u32,
}
/// One offline copy, or a file waiting to become one.
#[derive(uniffi::Record)]
pub struct DownloadRow {
    pub series: String,
    pub name: String,
    pub release: u32,
    pub label: String,
    /// `queued`, `running`, `paused`, `failed`, `saved`, or `outdated` when the
    /// file changed in Drive after it was saved.
    pub state: String,
    pub size: u64,
    pub done: u64,
    pub error: String,
}
#[derive(uniffi::Record)]
pub struct Storage {
    /// Downloaded pages and covers that can be fetched again.
    pub cache: u64,
    pub saved: u64,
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
type Job = Box<dyn FnOnce(&Cloud) + Send>;

/// What a request waits behind. Only requests of its own kind: a folder scan
/// or a cover must never hold up the page the reader is looking at.
#[derive(Clone, Copy)]
enum Lane {
    Page,
    /// Pages the reader has not asked for yet, and thumbnails.
    Ahead,
    Cover,
    /// Signing in, browsing, scanning, sync and AniList.
    Catalog,
    Download,
}
const LANES: [(&str, usize); 5] = [
    ("read-page", 1),
    ("read-ahead", 2),
    ("read-cover", 2),
    ("read-catalog", 1),
    ("read-download", 1),
];

// Runtime::block_on polls its outer future on the calling thread. Android
// coroutine threads can overflow before that future ever yields to Tokio.
// Keep the synchronous FFI but run all network work on owned native stacks.
// What only asks the database runs on the caller.
#[derive(uniffi::Object)]
pub struct Drive {
    cloud: Arc<Cloud>,
    lanes: Vec<mpsc::Sender<Job>>,
    pdf: Arc<dyn PdfPages>,
}
fn worker(name: &str, cloud: Arc<Cloud>, jobs: Arc<Mutex<Receiver<Job>>>) -> std::io::Result<()> {
    std::thread::Builder::new()
        .name(name.into())
        .stack_size(read_drive::DRIVE_STACK_BYTES)
        .spawn(move || {
            loop {
                let job = jobs.lock().unwrap_or_else(PoisonError::into_inner).recv();
                let Ok(job) = job else { return };
                // The caller of a job that panicked sees its reply dropped.
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job(&cloud)));
            }
        })
        .map(|_| ())
}
impl Drive {
    fn start(cloud: Cloud, pdf: Box<dyn PdfPages>) -> Result<Arc<Self>> {
        let cloud = Arc::new(cloud);
        let mut lanes = vec![];
        for (name, threads) in LANES {
            let (send, jobs) = mpsc::channel::<Job>();
            let jobs = Arc::new(Mutex::new(jobs));
            for _ in 0..threads {
                worker(name, cloud.clone(), jobs.clone()).map_err(|_| ReadError::Failed {
                    detail: "Could not start Drive worker".into(),
                })?;
            }
            lanes.push(send);
        }
        Ok(Arc::new(Self {
            cloud,
            lanes,
            pdf: pdf.into(),
        }))
    }

    fn call<T: Send + 'static>(
        &self,
        lane: Lane,
        work: impl FnOnce(&Cloud) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let stopped = || ReadError::Failed {
            detail: "Drive worker stopped. Restart Proton Read.".into(),
        };
        let (reply, result) = mpsc::sync_channel(1);
        self.lanes[lane as usize]
            .send(Box::new(move |cloud| {
                let _ = reply.send(work(cloud));
            }))
            .map_err(|_| stopped())?;
        result.recv().map_err(|_| stopped())?
    }
}
/// The page label, its place within the chapter where one is known.
fn page_label(chapters: &[(String, usize, usize)], page: usize, count: u32) -> String {
    chapters
        .iter()
        .find(|(_, a, z)| (*a..*z).contains(&page))
        .map(|(num, a, z)| format!("Ch. {num} · {} / {}", page + 1 - a, z - a))
        .unwrap_or_else(|| format!("{} / {count}", page + 1))
}
fn cloud_frame(c: &Cloud, pdf: &dyn PdfPages, id: &str, place: Place) -> Result<CloudFrame> {
    let b = c.book(id)?;
    let i = place.release as usize;
    let doc = b.docs.get(i).ok_or_else(|| ReadError::Failed {
        detail: "This file is no longer in the catalog.".into(),
    })?;
    let _guard = c.guard();
    let resolve = |count: u32| {
        if place.page == u32::MAX {
            count.saturating_sub(1)
        } else {
            place.page
        }
    };
    let (count, p, bytes, path, chapters) = if doc.pdf() {
        let path = c.saved_path(&b, i).ok_or_else(|| ReadError::Unsaved {
            detail: "A PDF is downloaded before it opens.".into(),
        })?;
        let path = path.to_string_lossy().into_owned();
        let mut count = b.pages[i] as u32;
        if count == 0 {
            count = pdf.count(path.clone())?;
            c.set_pages(id, i, count)?;
        }
        let p = resolve(count);
        if p >= count {
            return Err(ReadError::Failed {
                detail: "This page does not exist.".into(),
            });
        }
        (count, p, vec![], Some(path), vec![])
    } else {
        let s = c.stream(&b, i)?;
        let count = s.release.pages.len() as u32;
        let p = resolve(count);
        let bytes = s.read(p as usize).map_err(|_| ReadError::Failed {
            detail: "Page unavailable. Check your connection and try again.".into(),
        })?;
        (count, p, bytes, None, s.chapters.clone())
    };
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
        let last = chapters.last().and_then(|(n, _, _)| n.parse::<u32>().ok());
        b.docs
            .iter()
            .enumerate()
            .skip(i + 1)
            .find(|(_, d)| d.volume().is_some() || last.zip(d.chapter()).is_none_or(|(a, b)| b > a))
            .map(|(index, _)| Place {
                release: index as u32,
                page: 0,
            })
    };
    Ok(CloudFrame {
        actual: Place { page: p, ..place },
        frame: Frame {
            bytes,
            pdf: path,
            label: page_label(&chapters, p as usize, count),
            index: p,
            count,
            release_label: doc.label(),
            previous,
            next,
        },
    })
}
#[uniffi::export]
impl Drive {
    #[uniffi::constructor]
    pub fn new(
        path: String,
        store: Box<dyn SecretStore>,
        pdf: Box<dyn PdfPages>,
    ) -> Result<Arc<Self>> {
        Self::start(Cloud::new(path.as_ref(), Arc::new(Secrets(store)))?, pdf)
    }
    pub fn username(&self) -> String {
        self.cloud.username()
    }
    pub fn login(&self, user: String, password: String, answer: String) -> Result<String> {
        self.call(Lane::Catalog, move |c| {
            Ok(c.login(&user, &password, &answer)?)
        })
    }
    pub fn cancel(&self) {
        self.cloud.cancel();
    }
    /// Also deletes every offline copy that came from the account.
    pub fn logout(&self) -> Result<()> {
        self.call(Lane::Catalog, |c| Ok(c.logout()?))
    }
    pub fn folders(&self, parent: String) -> Result<Vec<SourceRow>> {
        self.call(Lane::Catalog, move |c| {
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
        self.call(Lane::Catalog, move |c| {
            Ok(c.add_folder(&label, &folder)? as u32)
        })
    }
    pub fn add_link(&self, label: String, url: String, password: String) -> Result<u32> {
        self.call(Lane::Catalog, move |c| {
            Ok(c.add_link(&label, &url, password)? as u32)
        })
    }
    pub fn sources(&self) -> Result<Vec<SourceRow>> {
        Ok(self.cloud.sources()?.into_iter().map(Into::into).collect())
    }
    pub fn refresh(&self, id: String) -> Result<u32> {
        self.call(Lane::Catalog, move |c| Ok(c.refresh(&id)? as u32))
    }
    /// Rescan what was last scanned more than `age_ms` ago. Returns whether
    /// anything was scanned.
    pub fn refresh_stale(&self, age_ms: i64) -> Result<bool> {
        self.call(Lane::Catalog, move |c| Ok(c.refresh_stale(age_ms)?))
    }
    pub fn remove(&self, id: String) -> Result<()> {
        self.call(Lane::Catalog, move |c| Ok(c.remove(&id)?))
    }
    pub fn titles(&self) -> Result<Vec<CloudTitle>> {
        Ok(self
            .cloud
            .titles()?
            .into_iter()
            .map(|t| CloudTitle {
                id: t.id,
                name: t.name,
                source: t.source,
                detail: t.detail,
                started: t.started,
                updated: t.updated,
                percent: t.percent,
                finished: t.finished,
                added: t.added,
                files: t.files as u32,
                saved: t.saved as u32,
            })
            .collect())
    }
    pub fn search(&self, query: String) -> Result<Vec<MangaMatch>> {
        self.call(Lane::Catalog, move |c| {
            Ok(c.search(&query)?.into_iter().map(Into::into).collect())
        })
    }
    pub fn matching(&self, id: String) -> Result<Option<MangaMatch>> {
        Ok(self.cloud.matching(&id)?.map(Into::into))
    }
    pub fn choose(&self, id: String, selection: Option<MangaMatch>) -> Result<()> {
        Ok(self.cloud.choose(
            &id,
            selection.map(|m| Match {
                id: m.id,
                title: m.title,
                info: m.info,
                image: m.image,
            }),
        )?)
    }
    /// The cover of a Drive series, or the artwork chosen for a `local:` one.
    /// Empty when there is none.
    pub fn cover(&self, id: String) -> Result<Vec<u8>> {
        self.call(Lane::Cover, move |c| Ok(c.cover(&id, true)?))
    }
    pub fn info(&self, id: String) -> Result<String> {
        Ok(self.cloud.book(&id)?.info.clone())
    }
    pub fn book(&self, id: String) -> Result<Book> {
        let b = self.cloud.book(&id)?;
        let (release, page) = b.resume.unwrap_or_default();
        let started = b.resume.is_some();
        let at = b.at();
        Ok(Book {
            series: b.name.clone(),
            finished: b.finished,
            resume: Place {
                release: release as u32,
                page: page as u32,
            },
            rtl: b.rtl,
            resume_label: if started {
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
                    read: b.file_read(i),
                    current: started && i == release,
                    group: String::new(),
                    keys: b.file_keys(i),
                })
                .collect(),
            contents: b
                .chapters
                .iter()
                .enumerate()
                .map(|(k, (n, i, p))| Item {
                    label: format!("Chapter {n}"),
                    detail: String::new(),
                    place: Place {
                        release: *i as u32,
                        page: *p as u32,
                    },
                    read: b.chapter_read(k),
                    current: at == Some(k),
                    group: b.docs[*i]
                        .volume()
                        .map(|n| format!("Volume {n}"))
                        .unwrap_or_default(),
                    keys: vec![read_drive::chapter_mark(n)],
                })
                .collect(),
        })
    }
    /// One page. `ahead` marks one the reader is not waiting for.
    pub fn frame(&self, id: String, place: Place, ahead: bool) -> Result<CloudFrame> {
        let pdf = self.pdf.clone();
        let lane = if ahead { Lane::Ahead } else { Lane::Page };
        self.call(lane, move |c| cloud_frame(c, &*pdf, &id, place))
    }
    pub fn remember(&self, id: String, place: Place, rtl: bool) -> Result<()> {
        let b = self.cloud.book(&id)?;
        Ok(self
            .cloud
            .save(&b, place.release as usize, place.page, rtl)?)
    }
    pub fn mark(&self, id: String, keys: Vec<String>, read: bool) -> Result<Book> {
        self.cloud.mark_items(&id, &keys, read)?;
        self.book(id)
    }
    /// Mark a whole series read, or unread again, which forgets its place.
    pub fn mark_series(&self, id: String, read: bool) -> Result<()> {
        Ok(self.cloud.mark_series(&id, read)?)
    }
    pub fn bookmarks(&self, id: String) -> Result<Vec<Item>> {
        let b = self.cloud.book(&id)?;
        Ok(self
            .cloud
            .marks(&b)?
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
                group: String::new(),
                keys: vec![],
            })
            .collect())
    }
    pub fn set_bookmark(&self, id: String, place: Place, enabled: bool) -> Result<Vec<Item>> {
        let b = self.cloud.book(&id)?;
        self.cloud
            .mark(&b, place.release as usize, place.page, enabled)?;
        self.bookmarks(id)
    }

    /// Queue files for reading offline.
    pub fn save(&self, id: String, releases: Vec<u32>) -> Result<()> {
        Ok(self.cloud.save_files(&id, &indices(releases))?)
    }
    /// Delete offline copies, or stop waiting for them.
    pub fn unsave(&self, id: String, releases: Vec<u32>) -> Result<()> {
        Ok(self.cloud.unsave_files(&id, &indices(releases))?)
    }
    pub fn downloads(&self) -> Result<Vec<DownloadRow>> {
        Ok(self
            .cloud
            .downloads()?
            .into_iter()
            .map(|d| DownloadRow {
                series: d.series,
                name: d.name,
                release: d.release as u32,
                label: d.label,
                state: d.state,
                size: d.size,
                done: d.done,
                error: d.error,
            })
            .collect())
    }
    /// Download the next queued file. Returns after it is complete, with false
    /// once there is nothing left to do.
    pub fn download_next(&self) -> Result<bool> {
        self.call(Lane::Download, |c| Ok(c.download_next()?))
    }
    /// Keep the partial file and stop until it is saved again.
    pub fn pause_downloads(&self) -> Result<()> {
        Ok(self.cloud.pause_downloads()?)
    }
    /// Stop now, but leave everything queued for the next `download_next`.
    pub fn stop_downloads(&self) {
        self.cloud.stop_downloads();
    }
    pub fn storage(&self) -> Storage {
        Storage {
            cache: self.cloud.cache_bytes(),
            saved: self.cloud.saved_bytes(),
        }
    }
    pub fn clear_cache(&self) -> Result<()> {
        self.call(Lane::Catalog, |c| {
            c.clear_cache();
            Ok(())
        })
    }

    /// When this device last synced, 0 if not yet, nothing while sync is off.
    pub fn synced(&self) -> Result<Option<i64>> {
        Ok(self.cloud.synced()?)
    }
    pub fn set_sync(&self, enabled: bool) -> Result<()> {
        Ok(self.cloud.set_sync(enabled)?)
    }
    /// Sync now, if sync is on. Returns the series other devices changed.
    pub fn sync_now(&self) -> Result<Vec<String>> {
        self.call(Lane::Catalog, |c| Ok(c.sync_now()?))
    }
    /// Turn sync off and move its files in Drive to the trash.
    pub fn delete_synced(&self) -> Result<()> {
        self.call(Lane::Catalog, |c| Ok(c.delete_synced()?))
    }
}
fn indices(releases: Vec<u32>) -> Vec<usize> {
    releases.into_iter().map(|i| i as usize).collect()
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

    struct NoPdf;
    impl PdfPages for NoPdf {
        fn count(&self, _: String) -> Result<u32> {
            unreachable!()
        }
    }
    fn drive() -> Arc<Drive> {
        Drive::new(":memory:".into(), Box::new(EmptyStore), Box::new(NoPdf)).unwrap()
    }

    #[test]
    fn small_stack_caller_reuses_a_dedicated_drive_worker() {
        let drive = drive();
        let id = |_: &Cloud| Ok(std::thread::current().id());
        let worker = drive.call(Lane::Catalog, id).unwrap();
        std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(move || {
                assert_ne!(worker, std::thread::current().id());
                // A signed-out response must leave the worker usable.
                assert!(drive.folders(String::new()).is_err());
                assert!(drive.sources().unwrap().is_empty());
                assert!(drive.titles().unwrap().is_empty());
                assert_eq!(worker, drive.call(Lane::Catalog, id).unwrap());
            })
            .unwrap()
            .join()
            .unwrap();
    }

    #[test]
    fn a_page_does_not_wait_for_a_scan_a_cover_or_a_prefetch() {
        let drive = drive();
        let mut busy = vec![];
        let mut release = vec![];
        for (lane, threads) in [(Lane::Catalog, 1), (Lane::Cover, 2), (Lane::Ahead, 2)] {
            for _ in 0..threads {
                let (started, running) = mpsc::channel();
                let (go, wait) = mpsc::channel::<()>();
                let drive = drive.clone();
                busy.push(std::thread::spawn(move || {
                    drive.call(lane, move |_| {
                        started.send(()).unwrap();
                        let _ = wait.recv();
                        Ok(())
                    })
                }));
                running.recv().unwrap();
                release.push(go);
            }
        }
        drive.call(Lane::Page, |_| Ok(())).unwrap();
        assert!(drive.titles().unwrap().is_empty());
        drop(release);
        for job in busy {
            job.join().unwrap().unwrap();
        }
    }

    #[test]
    fn a_job_that_panics_does_not_take_its_lane_down() {
        let drive = drive();
        assert!(
            drive
                .call(Lane::Page, |_| -> Result<()> { panic!("expected") })
                .is_err()
        );
        drive.call(Lane::Page, |_| Ok(())).unwrap();
    }
}
