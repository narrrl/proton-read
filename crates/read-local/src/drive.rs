//! Experimental guest sessions. Links and passwords never enter argv or the catalog.
use anyhow::{Context, Result, ensure};
use proton_drive_rs::{ProtonDrivePublicLinkClient, RevisionReader};
use proton_sdk::config::ProtonClientConfiguration;
use read_core::{Catalog, Release};
use std::{
    collections::HashMap,
    io::{self, Read, Seek},
};
use tokio::runtime::Runtime;

use read_drive::stream::Window;
fn window<'a>(rt: &'a Runtime, revision: &'a RevisionReader) -> impl Read + Seek + 'a {
    Window::new(revision.block_sizes(), move |start, len| {
        rt.block_on(revision.read_at(start, len))
            .map_err(|_| io::Error::other("Drive block unavailable"))
    })
}

pub fn run() -> Result<()> {
    use std::io::{BufRead, IsTerminal};
    ensure!(
        !io::stdin().is_terminal(),
        "Pipe the link and optional second password line on stdin"
    );
    let mut lines = io::stdin().lock().lines();
    let url = lines.next().context("Missing link")??;
    ensure!(
        url.starts_with("https://drive.proton.me/urls/")
            || url.starts_with("https://drive.proton.com/urls/"),
        "Expected a Proton Drive share"
    );
    let password = lines.next().transpose()?;
    let rt = Runtime::new()?;
    let config =
        ProtonClientConfiguration::new(concat!("external-drive-read@", env!("CARGO_PKG_VERSION")));
    let client = rt
        .block_on(ProtonDrivePublicLinkClient::open(
            config,
            &url,
            password.as_deref().filter(|s| !s.is_empty()),
        ))
        .map_err(|_| {
            anyhow::anyhow!("Could not open share. Check the link, password and connection.")
        })?;
    let root = rt
        .block_on(client.get_root_node())
        .map_err(|_| anyhow::anyhow!("Share unavailable"))?;
    let title = root.name.clone();
    let nodes = if root.is_file() {
        vec![root]
    } else {
        let ids = rt
            .block_on(client.enumerate_folder_children_node_uids(&root.uid))
            .map_err(|_| anyhow::anyhow!("Cannot list folder"))?;
        rt.block_on(client.enumerate_nodes(&ids))
            .map_err(|_| anyhow::anyhow!("Cannot read folder entries"))?
    };
    let mut revisions = HashMap::new();
    let mut releases = vec![];
    for node in nodes {
        if !node.is_file()
            || !node.name.rsplit_once('.').is_some_and(|(_, ext)| {
                ext.eq_ignore_ascii_case("cbz") || ext.eq_ignore_ascii_case("zip")
            })
        {
            continue;
        }
        ensure!(
            !revisions.contains_key(&node.name),
            "Ambiguous duplicate archive names"
        );
        let revision = rt
            .block_on(client.open_revision(&node.uid))
            .map_err(|_| anyhow::anyhow!("Cannot open revision"))?;
        if let Ok(release) = Release::inspect(node.name.clone(), window(&rt, &revision)) {
            releases.push(release);
            revisions.insert(node.name, revision);
        } else {
            eprintln!("Skipped an unreadable archive")
        }
    }
    ensure!(
        !releases.is_empty(),
        "No readable CBZ or ZIP files in the share root"
    );
    let mut active = None;
    super::serve(&title, &Catalog::build(releases), true, |r, page| {
        if active
            .as_ref()
            .is_none_or(|(file, _): &(String, _)| file != &r.file)
        {
            active = Some((r.file.clone(), window(&rt, &revisions[&r.file])));
        }
        let (_, stream) = active.as_mut().unwrap();
        stream.rewind()?;
        r.read_page(stream, page)
    })
}

#[test]
fn jumps_only_fetch_touched_blocks() {
    use std::io::SeekFrom;
    let mut calls = vec![];
    let mut w = Window::new(&[2, 5, 3], |offset: u64, len: u64| {
        calls.push(offset);
        Ok((offset..offset + len).map(|i| i as u8).collect())
    });
    let mut out = [0; 2];
    w.seek(SeekFrom::End(-2)).unwrap();
    w.read_exact(&mut out).unwrap();
    assert_eq!(out, [8, 9]);
    w.rewind().unwrap();
    w.read_exact(&mut out).unwrap();
    assert_eq!(out, [0, 1]);
    w.seek(SeekFrom::Start(7)).unwrap();
    w.read_exact(&mut out).unwrap();
    assert_eq!(out, [7, 8]);
    assert!(w.seek(SeekFrom::End(-11)).is_err());
    assert_eq!(calls, [7, 0]);
}

#[test]
fn archive_directory_and_requested_page_skip_unrelated_payload() {
    use std::io::{Cursor, Write};
    use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    zip.start_file("c1 p1.jpg", options).unwrap();
    zip.write_all(&vec![1; 1024 * 1024]).unwrap();
    zip.start_file("c2 p2.jpg", options).unwrap();
    zip.write_all(b"selected page").unwrap();
    let data = zip.finish().unwrap().into_inner();
    let sizes: Vec<_> = data
        .chunks(64 * 1024)
        .map(|chunk| chunk.len() as u64)
        .collect();
    let mut fetched = 0;
    let mut w = Window::new(&sizes, |offset: u64, len: u64| {
        fetched += len;
        Ok(data[offset as usize..(offset + len) as usize].to_vec())
    });
    let r = Release::inspect("sample.cbz".into(), &mut w).unwrap();
    w.rewind().unwrap();
    assert_eq!(r.read_page(w, 1).unwrap(), b"selected page");
    assert!(fetched < 256 * 1024, "transferred {fetched} bytes");
}
