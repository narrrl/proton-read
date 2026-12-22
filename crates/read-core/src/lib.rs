//! One series, one language and numbering scheme per catalog.
use anyhow::{Result, ensure};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{
    cmp::Ordering,
    collections::BTreeMap,
    io::{Read, Seek},
    sync::LazyLock,
};
pub use zip::ZipArchive;

const MAX_IMAGE: u64 = 64 * 1024 * 1024;
static CHAPTER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(?:^|[^\pL\d])(?:chapter|ch|c)[ ._#-]*(\d{1,8}(?:\.\d{1,6})?[a-z]?)(?:$|[^\pL\d])",
    )
    .unwrap()
});
static VOLUME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:^|[^\pL\d])(?:volume|vol|v)[ ._#-]*(\d{1,6})(?:$|[^\pL\d])").unwrap()
});
static BARE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:^|[\s_#])(\d{1,8}(?:\.\d{1,6})?[a-z]?)$").unwrap());
static RANGE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^\s*[-–—]\s*(?:c(?:h(?:apter)?)?\s*)?\d").unwrap());

fn normalized(s: &str) -> String {
    let n = s.trim_start_matches('0');
    if n.is_empty() || !n.starts_with(|c: char| c.is_ascii_digit()) {
        format!("0{n}")
    } else {
        n.to_owned()
    }
}

// Compare digit runs without parsing arbitrary-length integers from archive names.
pub fn natural(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a, b);
    while !x.is_empty() && !y.is_empty() {
        let digit = x.as_bytes()[0].is_ascii_digit();
        if digit != y.as_bytes()[0].is_ascii_digit() {
            return x.as_bytes()[0].cmp(&y.as_bytes()[0]);
        }
        let run = |s: &str| {
            s.bytes()
                .take_while(|c| c.is_ascii_digit() == digit)
                .count()
        };
        let (p, q) = (run(x), run(y));
        let (l, r) = (&x[..p], &y[..q]);
        let ord = if digit {
            let (l, r) = (l.trim_start_matches('0'), r.trim_start_matches('0'));
            l.len().cmp(&r.len()).then(l.cmp(r))
        } else {
            l.cmp(r)
        };
        if !ord.is_eq() {
            return ord;
        }
        (x, y) = (&x[p..], &y[q..]);
    }
    x.len().cmp(&y.len()).then(a.cmp(b))
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Page {
    pub name: String,
    index: usize,
}
#[derive(Debug, Serialize, Deserialize)]
pub struct Release {
    pub file: String,
    pub volume: Option<u32>,
    pub pages: Vec<Page>,
    /// A PDF: the platform renders its pages, and `pages` only counts them.
    #[serde(default)]
    pub pdf: bool,
}
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Span {
    pub release: usize,
    pub start: usize,
    pub end: usize, // exclusive
}
#[derive(Debug, Serialize)]
pub struct Chapter {
    pub number: String,
    pub versions: Vec<Span>,
}
#[derive(Debug, Serialize)]
pub struct Catalog {
    pub releases: Vec<Release>,
    pub chapters: Vec<Chapter>,
    pub unresolved: Vec<usize>,
    pub gaps: Vec<(u32, u32)>,
}

fn token(re: &Regex, name: &str) -> Option<String> {
    let captures = re.captures(name)?;
    let m = captures.get(1)?;
    if RANGE.is_match(&name[m.end()..]) {
        return None;
    }
    Some(normalized(m.as_str()).to_ascii_lowercase())
}

fn bare(file: &str) -> Option<(&str, String)> {
    let stem = file.rsplit_once('.')?.0.split(['(', '[']).next()?.trim();
    let m = BARE.captures(stem)?.get(1)?;
    if matches!(m.as_str().parse::<u32>(), Ok(1900..=2099)) {
        return None;
    }
    Some((
        stem[..m.start()].trim(),
        normalized(m.as_str()).to_ascii_lowercase(),
    ))
}

fn extension(name: &str) -> &str {
    name.rsplit_once('.').map_or("", |(_, ext)| ext)
}

fn supported(name: &str) -> bool {
    !name.contains(['\\', '\0'])
        && !name
            .split('/')
            .any(|p| p.starts_with('.') || p.is_empty() || p == "__MACOSX")
        && name.rsplit_once('.').is_some_and(|(_, ext)| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "webp"
            )
        })
}

impl Release {
    pub fn volume_number(name: &str) -> Option<u32> {
        token(&VOLUME, name)?.parse().ok()
    }
    pub fn chapter_number(name: &str) -> Option<String> {
        token(&CHAPTER, name).or_else(|| bare(name).map(|(_, n)| n))
    }
    pub fn is_pdf(name: &str) -> bool {
        extension(name).eq_ignore_ascii_case("pdf")
    }
    /// A file this app can open, going by its name.
    pub fn is_readable(name: &str) -> bool {
        ["cbz", "zip", "pdf"]
            .iter()
            .any(|ext| extension(name).eq_ignore_ascii_case(ext))
    }
    /// The series a single file probably belongs to: its name up to the volume
    /// or chapter number, without bracketed release notes.
    pub fn series_name(file: &str) -> String {
        let mut file = file.trim();
        // "[Group] Title 01.cbz": the group is not the title.
        while let Some((_, rest)) = file.strip_prefix('[').and_then(|s| s.split_once(']')) {
            file = rest.trim_start();
        }
        let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
        let stem = stem.split(['(', '[']).next().unwrap_or_default();
        let end = [&*VOLUME, &*CHAPTER]
            .iter()
            .filter_map(|re| Some(re.find(stem)?.start()))
            .chain(bare(file).map(|(prefix, _)| prefix.len()))
            .min()
            .unwrap_or(stem.len());
        let name = stem[..end]
            .replace('_', " ")
            .trim_matches(|c: char| c.is_whitespace() || "-–—.,#".contains(c))
            .to_owned();
        if name.is_empty() {
            stem.trim().to_owned()
        } else {
            name
        }
    }
    /// A PDF of `count` pages, as the platform's renderer reported it.
    pub fn pdf(file: String, count: usize) -> Result<Self> {
        ensure!(count > 0, "this PDF has no pages");
        ensure!(count <= 20_000, "too many pages");
        Ok(Self {
            volume: Self::volume_number(&file),
            file,
            pages: (0..count)
                .map(|index| Page {
                    name: String::new(),
                    index,
                })
                .collect(),
            pdf: true,
        })
    }
    /// Only read the directory, never decompress pages during discovery.
    pub fn inspect(file: String, reader: impl Read + Seek) -> Result<Self> {
        Self::from_archive(file, &ZipArchive::new(reader)?)
    }
    /// [`Self::inspect`] over an archive the caller keeps open.
    pub fn from_archive<R: Read + Seek>(file: String, archive: &ZipArchive<R>) -> Result<Self> {
        ensure!(archive.len() <= 20_000, "too many archive entries");
        let mut pages = Vec::new();
        for index in 0..archive.len() {
            let entry = archive.by_index_data(index)?;
            let name = entry.name()?;
            if !supported(&name) {
                continue;
            }
            ensure!(
                name.len() <= 2048
                    && entry.is_file()
                    && !entry.is_symlink()
                    && !entry.encrypted()
                    && entry.size() <= MAX_IMAGE,
                "unsafe or oversized image entry"
            );
            pages.push(Page {
                name: name.into_owned(),
                index,
            });
        }
        ensure!(!pages.is_empty(), "no supported pages");
        pages.sort_by(|a, b| natural(&a.name, &b.name));
        let volume = token(&VOLUME, &file).and_then(|v| v.parse().ok());
        Ok(Self {
            file,
            volume,
            pages,
            pdf: false,
        })
    }

    pub fn read_page(&self, reader: impl Read + Seek, ordinal: usize) -> Result<Vec<u8>> {
        self.page_from(&mut ZipArchive::new(reader)?, ordinal)
    }

    /// One page of an archive that is already open. Parsing the directory again
    /// for every page costs more than most pages do.
    pub fn page_from<R: Read + Seek>(
        &self,
        archive: &mut ZipArchive<R>,
        ordinal: usize,
    ) -> Result<Vec<u8>> {
        let page = self
            .pages
            .get(ordinal)
            .ok_or_else(|| anyhow::anyhow!("unknown page"))?;
        let entry = archive.by_index(page.index)?;
        ensure!(
            entry.name()? == page.name && entry.size() <= MAX_IMAGE,
            "archive changed, rescan"
        );
        let mut bytes = Vec::new();
        entry.take(MAX_IMAGE + 1).read_to_end(&mut bytes)?;
        ensure!(bytes.len() as u64 <= MAX_IMAGE, "image too large");
        Ok(bytes)
    }
}

impl Catalog {
    pub fn build(mut releases: Vec<Release>) -> Self {
        // Collected editions first. The reader can pin an existing locator instead.
        releases.sort_by(|a, b| {
            b.volume
                .is_some()
                .cmp(&a.volume.is_some())
                .then(a.volume.cmp(&b.volume))
                .then_with(|| natural(&a.file, &b.file))
        });
        let mut siblings = BTreeMap::new();
        for release in &releases {
            if release.volume.is_none()
                && let Some((prefix, _)) = bare(&release.file)
            {
                *siblings.entry(prefix).or_insert(0usize) += 1;
            }
        }
        let mut map: BTreeMap<String, Vec<Span>> = BTreeMap::new();
        let mut unresolved = Vec::new();
        for (i, r) in releases.iter().enumerate() {
            let outer = token(&CHAPTER, &r.file).or_else(|| {
                let (prefix, n) = bare(&r.file)?;
                (r.volume.is_none() && siblings.get(prefix).copied().unwrap_or(0) > 1).then_some(n)
            });
            let labels: Vec<_> = r.pages.iter().map(|p| token(&CHAPTER, &p.name)).collect();
            let mut spans = Vec::new();
            if labels.iter().all(Option::is_none) {
                if let Some(n) = outer {
                    spans.push((n, 0, r.pages.len()))
                }
            } else if labels.iter().all(Option::is_some) {
                let mut start = 0;
                for end in 1..=labels.len() {
                    if end == labels.len() || labels[end] != labels[start] {
                        spans.push((labels[start].clone().unwrap(), start, end));
                        start = end;
                    }
                }
                // Do not turn conflicting chapter runs into alternate versions.
                if spans.windows(2).any(|p| !natural(&p[0].0, &p[1].0).is_lt()) {
                    spans.clear();
                }
            }
            if spans.is_empty() {
                unresolved.push(i)
            }
            for (n, start, end) in spans {
                map.entry(n).or_default().push(Span {
                    release: i,
                    start,
                    end,
                });
            }
        }
        // The same number in different volumes can indicate local numbering.
        // Leave those volumes intact rather than hiding one behind a version picker.
        let mut ambiguous = std::collections::BTreeSet::new();
        for versions in map.values() {
            let mut volumes = versions.iter().filter_map(|v| releases[v.release].volume);
            if let Some(first) = volumes.next()
                && volumes.any(|n| n != first)
            {
                ambiguous.extend(
                    versions
                        .iter()
                        .filter(|v| releases[v.release].volume.is_some())
                        .map(|v| v.release),
                );
            }
        }
        if !ambiguous.is_empty() {
            map.retain(|_, versions| {
                versions.retain(|v| !ambiguous.contains(&v.release));
                !versions.is_empty()
            });
            unresolved.extend(ambiguous);
            unresolved.sort_unstable();
        }
        let mut chapters: Vec<_> = map
            .into_iter()
            .map(|(number, versions)| Chapter { number, versions })
            .collect();
        chapters.sort_by(|a, b| natural(&a.number, &b.number));
        let integers: Vec<u32> = chapters
            .iter()
            .filter_map(|c| c.number.parse().ok())
            .collect();
        let gaps = integers
            .windows(2)
            .filter(|p| p[1] > p[0] + 1)
            .map(|p| (p[0] + 1, p[1] - 1))
            .collect();
        Self {
            releases,
            chapters,
            unresolved,
            gaps,
        }
    }
}
