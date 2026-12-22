use read_core::{Catalog, Release};
use std::io::{Cursor, Write};
use zip::{ZipWriter, write::SimpleFileOptions};

fn archive(names: &[&str]) -> Cursor<Vec<u8>> {
    let mut zip = ZipWriter::new(Cursor::new(vec![]));
    for name in names {
        zip.start_file(*name, SimpleFileOptions::default()).unwrap();
        zip.write_all(name.as_bytes()).unwrap();
    }
    zip.finish().unwrap()
}

fn release(name: &str, pages: &[&str]) -> Release {
    Release::inspect(name.to_string(), archive(pages)).unwrap()
}

#[test]
fn mixed_series_and_later_collected_edition() {
    let mut releases = vec![];
    let mut chapter = 1;
    for (i, count) in [
        7, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 6, 9, 10, 11, 10, 10, 11, 11, 11,
    ]
    .into_iter()
    .enumerate()
    {
        let names: Vec<_> = (chapter..chapter + count)
            .rev()
            .map(|n| format!("Harbor - c{n:03} (v{:02}) - p001.png", i + 1))
            .collect();
        releases.push(release(
            &format!("Harbor v{:02} (2026) (f2).cbz", i + 1),
            &names.iter().map(String::as_str).collect::<Vec<_>>(),
        ));
        chapter += count;
    }
    for n in 187..=230 {
        releases.push(release(
            &format!("Harbor {n} (2026) (Digital).cbz"),
            &["001.jpg", "000.jpg"],
        ));
    }
    let a = Catalog::build(releases);
    assert_eq!(a.releases.len(), 64);
    assert!(a.gaps.is_empty() && a.unresolved.is_empty());
    assert_eq!(a.chapters.len(), 230);
    for (i, c) in a.chapters.iter().enumerate() {
        assert_eq!(c.number, (i + 1).to_string());
        assert_eq!(c.versions.len(), 1);
    }
    assert_eq!(a.chapters[185].versions[0].release, 19);
    assert_eq!(a.chapters[186].versions[0].release, 20);
    let mut releases = a.releases;
    releases.push(release(
        "Harbor v21.cbz",
        &["c187/page1.jpg", "c188/page1.jpg"],
    ));
    let b = Catalog::build(releases);
    assert_eq!(b.chapters.len(), 230);
    let versions = &b.chapters[186].versions;
    assert_eq!(versions.len(), 2);
    assert_eq!(b.releases[versions[0].release].volume, Some(21));
    assert_eq!(b.releases[versions[1].release].volume, None);
}

#[test]
fn spread_is_one_page_and_sorted_ordinal_reads_correct_bytes() {
    let names = [
        "c176 p008.png",
        "c176 p10-p11.png",
        "c176 p000.jpg",
        "c176 p9.png",
        "ComicInfo.xml",
        "__MACOSX/foo.jpg",
    ];
    let r = release("Harbor v20.cbz", &names);
    assert_eq!(r.pages.len(), 4);
    for (i, expected) in [2, 0, 3, 1].into_iter().enumerate() {
        assert_eq!(
            r.read_page(archive(&names), i).unwrap(),
            names[expected].as_bytes()
        );
    }
    assert!(r.read_page(archive(&names), 4).is_err());
    assert!(r.read_page(archive(&["different.jpg"]), 0).is_err());
}

#[test]
fn no_guesses_for_missing_boundaries_range_or_year() {
    let a = Catalog::build(vec![
        release("Harbor v20.cbz", &["000.jpg", "001.jpg"]),
        release("Harbor c10-18.cbz", &["000.jpg"]),
        release("Harbor 2025.cbz", &["000.jpg"]),
        release("Harbor 2026.cbz", &["000.jpg"]),
        release("Harbor v21.cbz", &["cover.jpg", "c188 p1.jpg"]),
    ]);
    assert!(a.chapters.is_empty());
    assert_eq!(a.unresolved.len(), 5);
}

#[test]
fn bonuses_and_gaps() {
    let a = Catalog::build(vec![
        release("Harbor Chapter 012.5.cbz", &["0.jpg"]),
        release("Harbor Ch. 12.cbz", &["0.jpg"]),
        release("Harbor c15.cbz", &["0.jpg"]),
        release("Harbor c12a.cbz", &["0.jpg"]),
    ]);
    assert_eq!(
        a.chapters
            .iter()
            .map(|c| c.number.as_str())
            .collect::<Vec<_>>(),
        ["12", "12.5", "12a", "15"]
    );
    assert_eq!(a.gaps, [(13, 14)]);
}

#[test]
fn rejects_broken_archives_and_ignores_traversal() {
    assert!(Release::inspect("broken.cbz".into(), Cursor::new(b"broken")).is_err());
    assert!(Release::inspect("empty.cbz".into(), archive(&["../page.jpg", "README.md"])).is_err());
}

#[test]
fn numbering_restart_keeps_both_volumes_readable() {
    let a = Catalog::build(vec![
        release("Harbor v01.cbz", &["c1/01.jpg", "c2/01.jpg"]),
        release("Harbor v02.cbz", &["c1/01.jpg", "c2/01.jpg", "c3/01.jpg"]),
        release("Harbor c04.cbz", &["0.jpg"]),
    ]);
    assert_eq!(a.unresolved, [0, 1]);
    assert_eq!(a.chapters.len(), 1);
    assert_eq!(a.chapters[0].number, "4");
}

#[test]
fn series_names_come_from_the_part_before_the_number() {
    for (file, series) in [
        ("Harbor v20 (2026) (Digital).cbz", "Harbor"),
        ("Harbor - c187.zip", "Harbor"),
        ("Glass Harbor 012.cbz", "Glass Harbor"),
        ("Glass_Harbor_Vol_3.cbz", "Glass Harbor"),
        ("[Group] Harbor 04.cbz", "Harbor"),
        ("Harbor 2024.cbz", "Harbor 2024"),
        ("Harbor.pdf", "Harbor"),
    ] {
        assert_eq!(Release::series_name(file), series, "{file}");
    }
}

#[test]
fn a_pdf_is_counted_but_never_read_here() {
    let r = Release::pdf("Harbor v2.pdf".into(), 3).unwrap();
    assert!(r.pdf && Release::is_pdf("a.PDF") && !Release::is_pdf("pdf"));
    assert_eq!((r.volume, r.pages.len()), (Some(2), 3));
    assert!(Release::pdf("a.pdf".into(), 0).is_err());
    let c = Catalog::build(vec![r, release("Harbor c9.cbz", &["1.jpg"])]);
    assert_eq!(c.chapters.len(), 1);
    assert_eq!(c.unresolved, [0]);
}
