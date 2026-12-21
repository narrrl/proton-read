use anyhow::{Result, ensure};
use proton_drive_rs::RevisionReader;
use read_core::{Catalog, Release};
use serde::Deserialize;
use std::{
    collections::VecDeque,
    io::{self, Read, Seek, SeekFrom},
    sync::Arc,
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

type Fetch = Box<dyn FnMut(u64, u64) -> io::Result<Vec<u8>> + Send>;
pub struct Stream {
    pub key: String,
    pub release: Release,
    pub chapters: Vec<(String, usize, usize)>,
    pub info: String,
    window: Window<Fetch>,
}
impl Stream {
    pub fn open(
        key: String,
        name: String,
        rt: Arc<Runtime>,
        revision: RevisionReader,
    ) -> Result<Self> {
        let sizes = revision.block_sizes().to_vec();
        let fetch: Fetch = Box::new(move |start, len| {
            rt.block_on(revision.read_at(start, len))
                .map_err(|_| io::Error::other("Drive block unavailable"))
        });
        let mut window = Window::new(&sizes, fetch);
        let release = Release::inspect(name, &mut window)?;
        let info = embedded_info(&mut window).unwrap_or_default();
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
            window,
        })
    }
    pub fn read(&mut self, page: usize) -> Result<Vec<u8>> {
        self.window.rewind()?;
        self.release.read_page(&mut self.window, page)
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
pub fn embedded_info(mut source: impl Seek + Read) -> Result<String> {
    source.rewind()?;
    let mut zip = zip::ZipArchive::new(source)?;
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
        embedded_info(z.finish()?)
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
