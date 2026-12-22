use anyhow::{Result, ensure};
use async_trait::async_trait;
use proton_drive_tree_rs::DriveTree;
use proton_media_rs::stream::{
    RangeStream, RevisionBlocks, RevisionOpener, SharedBlocks, StreamConfig, StreamSource,
};
use proton_media_rs::{DiskCacheConfig, Error as MediaError};
use proton_sdk::ids::NodeUid;
use read_core::{Catalog, Release, ZipArchive};
use serde::Deserialize;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    io::{self, Read, Seek, SeekFrom},
    path::PathBuf,
    sync::{Arc, Mutex, PoisonError},
};
use tokio::runtime::Runtime;
// A ZIP parser makes many tiny seeks. Fetch complete Drive blocks on misses.
// Keep only one active archive's hot blocks, even when indexing a large folder.
pub struct Window<F> {
    fetch: F,
    ends: Vec<u64>,
    pos: u64,
    hot: VecDeque<(u64, Vec<u8>)>,
}
impl<F> Window<F> {
    pub fn new(sizes: &[u64], fetch: F) -> Self {
        let mut total = 0;
        let ends = sizes
            .iter()
            .map(|n| {
                total += n;
                total
            })
            .collect();
        Self {
            fetch,
            ends,
            pos: 0,
            hot: VecDeque::new(),
        }
    }
}
impl<F> Seek for Window<F> {
    fn seek(&mut self, how: SeekFrom) -> io::Result<u64> {
        let new = match how {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::End(n) => self.ends.last().copied().unwrap_or(0).checked_add_signed(n),
            SeekFrom::Current(n) => self.pos.checked_add_signed(n),
        };
        self.pos = new.ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.pos)
    }
}
impl<F: FnMut(u64, u64) -> io::Result<Vec<u8>>> Read for Window<F> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let i = self.ends.partition_point(|&end| end <= self.pos);
        if i == self.ends.len() || out.is_empty() {
            return Ok(0);
        }
        let start = if i == 0 { 0 } else { self.ends[i - 1] };
        let len = self.ends[i] - start;
        if len > 16 * 1024 * 1024 {
            return Err(io::Error::other("Oversized block"));
        }
        if let Some(idx) = self.hot.iter().position(|(offset, _)| *offset == start) {
            let hit = self.hot.remove(idx).unwrap();
            self.hot.push_front(hit);
        } else {
            let bytes = (self.fetch)(start, len)?;
            if bytes.len() as u64 != len {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            self.hot.truncate(2);
            self.hot.push_front((start, bytes));
        }
        let bytes = &self.hot[0].1[(self.pos - start) as usize..];
        let n = out.len().min(bytes.len());
        out[..n].copy_from_slice(&bytes[..n]);
        self.pos += n as u64;
        Ok(n)
    }
}

/// Memory for decrypted blocks across every open archive. A volume is 25 to
/// 60 blocks, so this holds the current one and the next with room to spare.
const RING_BYTES: u64 = 96 * 1024 * 1024;
/// Blocks fetched ahead of the reader. One 4 MiB block holds a few pages, so
/// this keeps roughly a chapter downloaded ahead while reading forward.
const READAHEAD_BLOCKS: usize = 4;
/// Disk budget for blocks already read, so reopening a volume costs nothing.
pub const DISK_BYTES: u64 = 1024 * 1024 * 1024;

/// What the opener needs to open one archive: which tree it lives in, the
/// file, and the revision the catalog recorded.
type Wanted = (DriveTree, NodeUid, Option<String>);

/// Opens Drive revisions for [`StreamSource`]. The source calls it only on a
/// miss, so the caller registers each archive first with [`Blocks::open`].
#[derive(Default)]
struct Opener {
    wanted: Mutex<HashMap<String, Wanted>>,
}

#[async_trait]
impl RevisionOpener<String> for Opener {
    async fn open(&self, _scope: &str, key: &String) -> proton_media_rs::Result<SharedBlocks> {
        let (tree, uid, expected) = self
            .wanted
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(key)
            .cloned()
            .ok_or_else(|| MediaError::NotFound(format!("archive {key} was not requested")))?;
        let reader = tree
            .open_revision(&uid)
            .await
            .map_err(|e| MediaError::Source(Box::new(e)))?;
        if expected.is_some_and(|r| r != reader.revision_id()) {
            return Err(MediaError::NotFound(
                "This archive changed. Refresh its catalog.".into(),
            ));
        }
        Ok(Arc::new(RevisionBlocks::new(reader)))
    }
}

/// Proton Stream's block engine: a shared memory ring, an on-disk block cache,
/// read-ahead and an LRU of open revisions. Pages are read straight out of the
/// blocks that hold them; no archive is downloaded whole.
pub struct Blocks {
    source: StreamSource<String>,
    opener: Arc<Opener>,
    open: Mutex<HashSet<String>>,
}
impl Blocks {
    /// `cache` is where blocks persist between launches; `None` keeps them in
    /// memory only.
    pub fn new(rt: &Runtime, cache: Option<PathBuf>) -> Result<Self> {
        let opener = Arc::new(Opener::default());
        let mut config = StreamConfig::default()
            .with_ring_bytes(RING_BYTES)
            .with_readahead(READAHEAD_BLOCKS);
        if let Some(root) = cache {
            config = config.with_disk_cache(DiskCacheConfig::new(root).with_budget(DISK_BYTES));
        }
        let source = rt.block_on(StreamSource::new(opener.clone(), config))?;
        Ok(Self {
            source,
            opener,
            open: Mutex::default(),
        })
    }
    /// Open one archive, or reuse the revision already open under `key`. The
    /// key carries the catalog's revision id, so a changed file opens afresh.
    pub fn open(&self, rt: &Runtime, key: &str, wanted: Wanted) -> Result<RangeStream<String>> {
        self.want(key, wanted);
        let key = key.to_string();
        let range = rt.block_on(async {
            let range = self.source.open("", &key).await?;
            // The ZIP directory sits at the tail and ComicInfo.xml is usually
            // at either end: ask for both at once instead of one after another.
            range.warm_edges();
            Ok::<_, MediaError>(range)
        })?;
        self.open
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key);
        Ok(range)
    }
    /// Open one archive to copy it out whole. Reads what the block cache holds
    /// without pushing anything out of it.
    pub fn open_for_copy(
        &self,
        rt: &Runtime,
        key: &str,
        wanted: Wanted,
    ) -> Result<RangeStream<String>> {
        self.want(key, wanted);
        Ok(rt.block_on(self.source.open_for_copy("", &key.to_string()))?)
    }
    fn want(&self, key: &str, wanted: Wanted) {
        self.opener
            .wanted
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key.to_string(), wanted);
    }
    pub fn cached_bytes(&self) -> u64 {
        self.source.disk_stats().map_or(0, |s| s.stored_bytes)
    }
    pub fn clear_cache(&self, rt: &Runtime) {
        rt.block_on(self.source.clear_disk_cache());
    }
    /// Close every open revision, for a tree or session that is going away.
    /// With `wipe`, also delete the blocks kept on disk.
    pub fn reset(&self, rt: &Runtime, wipe: bool) {
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        for key in open.drain() {
            self.source.close("", &key);
        }
        self.opener
            .wanted
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
        if wipe {
            rt.block_on(self.source.clear_disk_cache());
        }
    }
}

/// Blocking `Read + Seek` over a [`RangeStream`], for the ZIP parser.
#[derive(Clone)]
pub struct Cursor {
    rt: Arc<Runtime>,
    range: RangeStream<String>,
    pos: u64,
}
impl Seek for Cursor {
    fn seek(&mut self, how: SeekFrom) -> io::Result<u64> {
        let new = match how {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::End(n) => self.range.size().checked_add_signed(n),
            SeekFrom::Current(n) => self.pos.checked_add_signed(n),
        };
        self.pos = new.ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.pos)
    }
}
impl Read for Cursor {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let n = self
            .rt
            .block_on(self.range.read_at(self.pos, out))
            .map_err(|_| io::Error::other("Drive block unavailable"))?;
        self.pos += n as u64;
        Ok(n)
    }
}

/// One open archive. Reading takes `&self`: each read works on its own copy of
/// the cursor over the shared directory, so a prefetch never holds up the page
/// the reader is waiting for.
pub struct Stream {
    pub key: String,
    pub release: Release,
    pub chapters: Vec<(String, usize, usize)>,
    pub info: String,
    archive: ZipArchive<Cursor>,
}
impl Stream {
    pub fn open(
        key: String,
        name: String,
        rt: Arc<Runtime>,
        range: RangeStream<String>,
    ) -> Result<Self> {
        let mut archive = ZipArchive::new(Cursor { rt, range, pos: 0 })?;
        let release = Release::from_archive(name, &archive)?;
        let info = embedded_info(&mut archive).unwrap_or_default();
        let mut catalog = Catalog::build(vec![release]);
        let chapters = catalog
            .chapters
            .iter()
            .map(|ch| {
                let v = &ch.versions[0];
                (ch.number.clone(), v.start, v.end)
            })
            .collect();
        Ok(Self {
            key,
            release: catalog.releases.remove(0),
            chapters,
            info,
            archive,
        })
    }
    pub fn read(&self, page: usize) -> Result<Vec<u8>> {
        self.release.page_from(&mut self.archive.clone(), page)
    }
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct ComicInfo {
    writer: String,
    penciller: String,
    year: i32,
    publisher: String,
    genre: String,
    summary: String,
}
fn embedded_info<R: Read + Seek>(zip: &mut ZipArchive<R>) -> Result<String> {
    let idx = zip
        .file_names()
        .position(|name| {
            name.is_ok_and(|n| {
                n.rsplit('/')
                    .next()
                    .is_some_and(|s| s.eq_ignore_ascii_case("ComicInfo.xml"))
            })
        })
        .ok_or_else(|| anyhow::anyhow!("No metadata"))?;
    let file = zip.by_index(idx)?;
    let mut xml = String::new();
    ensure!(file.size() <= 262144, "Metadata too large");
    file.take(262145).read_to_string(&mut xml)?;
    ensure!(
        xml.len() <= 262144 && !xml.contains("<!DOCTYPE"),
        "Unsupported metadata"
    );
    let info: ComicInfo = quick_xml::de::from_str(&xml)?;
    let mut parts = vec![info.writer, info.penciller, info.publisher];
    parts.dedup();
    if (1000..=9999).contains(&info.year) {
        parts.push(info.year.to_string())
    }
    parts.push(info.genre);
    let mut text = parts
        .into_iter()
        .filter(|s| !s.trim().is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    if !info.summary.is_empty() {
        text.push('\n');
        text.push_str(&info.summary)
    }
    Ok(text.trim().chars().take(2000).collect())
}

#[test]
fn comic_info_is_optional_and_bounded() -> Result<()> {
    use std::io::{Cursor, Write};
    use zip::{ZipWriter, write::SimpleFileOptions};
    let read = |xml: &str| -> Result<String> {
        let mut z = ZipWriter::new(Cursor::new(Vec::new()));
        z.start_file("page.jpg", SimpleFileOptions::default())?;
        z.start_file("volume/ComicInfo.xml", SimpleFileOptions::default())?;
        z.write_all(xml.as_bytes())?;
        embedded_info(&mut ZipArchive::new(z.finish()?)?)
    };
    assert_eq!(
        read(
            "<ComicInfo><Writer>A &amp; B</Writer><Year>2020</Year><Summary>Story</Summary></ComicInfo>"
        )?,
        "A & B · 2020\nStory"
    );
    assert!(read(&" ".repeat(262145)).is_err());
    Ok(())
}

#[test]
fn pages_read_through_split_blocks() -> Result<()> {
    use proton_media_rs::stream::MemoryBlocks;
    use std::io::{Cursor as Bytes, Write};
    use zip::{ZipWriter, write::SimpleFileOptions};
    let mut z = ZipWriter::new(Bytes::new(Vec::new()));
    for (name, fill) in [("002.jpg", 2u8), ("001.jpg", 1), ("ComicInfo.xml", 0)] {
        z.start_file(name, SimpleFileOptions::default())?;
        if fill == 0 {
            z.write_all(b"<ComicInfo><Writer>A</Writer></ComicInfo>")?;
        } else {
            z.write_all(&vec![fill; 3000])?;
        }
    }
    let bytes = z.finish()?.into_inner();
    // Uneven blocks so entries and the directory straddle block boundaries.
    let blocks = bytes.chunks(1000).map(<[u8]>::to_vec).collect();
    let rt = Arc::new(Runtime::new()?);
    let range = RangeStream::offline(
        "test".to_string(),
        Arc::new(MemoryBlocks::new("r1", blocks)),
        1 << 20,
    );
    let s = Stream::open("k".into(), "Vol 1.cbz".into(), rt, range)?;
    assert_eq!(s.release.pages.len(), 2);
    assert_eq!(s.info, "A");
    assert_eq!(s.read(0)?, vec![1; 3000]);
    assert_eq!(s.read(1)?, vec![2; 3000]);
    Ok(())
}
