use read_app::Library;
use std::{fs::File, io::Write, path::Path};
use zip::{ZipWriter, write::SimpleFileOptions};

fn import(lib: &mut Library, dir: &Path, name: &str, pages: &[&str]) {
    let tmp = tempfile::NamedTempFile::new_in(dir).unwrap();
    let mut zip = ZipWriter::new(File::create(tmp.path()).unwrap());
    for page in pages {
        zip.start_file(*page, SimpleFileOptions::default()).unwrap();
        zip.write_all(page.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    lib.import("Harbor", name, tmp.path(), 0).unwrap();
    assert!(lib.import("Harbor", name, tmp.path(), 0).is_err());
    assert!(tmp.path().exists());
}

#[test]
fn restart_and_new_edition_preserve_exact_page() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    {
        let mut lib = Library::open(dir).unwrap();
        import(&mut lib, dir, "Harbor v20.cbz", &["c186 p1.jpg"]);
        import(&mut lib, dir, "Harbor 187.cbz", &["02.jpg", "01.jpg"]);
        import(&mut lib, dir, "Harbor 188.cbz", &["01.jpg"]);
        import(&mut lib, dir, "Harbor 190.cbz", &["01.jpg"]);
        let s = lib.session("Harbor").unwrap();
        let first = s.turn(s.resume, true).unwrap();
        assert_eq!(s.read(first).unwrap(), b"01.jpg");
        let p = s.turn(first, true).unwrap();
        assert_eq!(s.read(p).unwrap(), b"02.jpg");
        lib.save(&s, p, false).unwrap();
    }
    let mut lib = Library::open(dir).unwrap();
    assert_eq!(lib.shelf().unwrap(), ["Harbor"]);
    import(
        &mut lib,
        dir,
        "Harbor v21.cbz",
        &["c187 page.jpg", "c188 page.jpg"],
    );
    let s = lib.session("Harbor").unwrap();
    assert!(!s.rtl);
    assert_eq!(s.read(s.resume).unwrap(), b"02.jpg");
    let next = s.turn(s.resume, true).unwrap();
    assert_eq!(s.read(next).unwrap(), b"c188 page.jpg");
    assert_eq!(s.turn(next, true), None);
    assert_eq!(
        s.read(s.turn(next, false).unwrap()).unwrap(),
        b"c187 page.jpg"
    );
}

#[test]
fn bad_import_does_not_create_series() {
    let tmp = tempfile::tempdir().unwrap();
    let mut lib = Library::open(tmp.path()).unwrap();
    let file = tempfile::NamedTempFile::new_in(tmp.path()).unwrap();
    assert!(lib.import("Broken", "bad.cbz", file.path(), 0).is_err());
    assert!(lib.shelf().unwrap().is_empty());
}

#[test]
fn marks_follow_the_original_edition_and_do_not_move_resume() {
    use read_app::Position;
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let mut lib = Library::open(dir).unwrap();
    import(&mut lib, dir, "Harbor c187.cbz", &["p1.jpg", "p2.jpg"]);
    let s = lib.session("Harbor").unwrap();
    let second = s.turn(s.resume, true).unwrap();
    lib.save(&s, s.resume, true).unwrap();
    lib.set_bookmark(&s, second, true).unwrap();
    lib.set_bookmark(&s, second, true).unwrap();
    assert!(
        lib.set_bookmark(
            &s,
            Position {
                release: 0,
                page: 99
            },
            true
        )
        .is_err()
    );
    drop(lib);
    let mut lib = Library::open(dir).unwrap();
    import(&mut lib, dir, "Harbor v21.cbz", &["c187 page.jpg"]);
    let s = lib.session("Harbor").unwrap();
    let marks = lib.bookmarks(&s).unwrap();
    assert_eq!(marks.len(), 1);
    assert_eq!(marks[0].release, 1);
    assert_eq!(s.read(marks[0]).unwrap(), b"p2.jpg");
    assert_eq!(s.read(s.resume).unwrap(), b"p1.jpg");
    lib.set_bookmark(&s, marks[0], false).unwrap();
    assert!(lib.bookmarks(&s).unwrap().is_empty());
}

#[test]
fn removal_is_scoped_and_cleanup_survives_restart() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let mut lib = Library::open(dir).unwrap();
    import(&mut lib, dir, "Harbor c1.cbz", &["page.jpg"]);
    let s = lib.session("Harbor").unwrap();
    lib.set_bookmark(&s, s.resume, true).unwrap();
    lib.save(&s, s.resume, false).unwrap();
    let source = dir.join("unrelated.cbz");
    std::fs::copy(dir.join("1.cbz"), &source).unwrap();
    lib.import("Other", "Harbor c1.cbz", &source, 0).unwrap();
    lib.remove_series("Harbor").unwrap();
    assert!(source.exists());
    assert!(!dir.join("1.cbz").exists());
    assert_eq!(lib.shelf().unwrap(), ["Other"]);
    import(&mut lib, dir, "Harbor c1.cbz", &["new.jpg"]);
    assert!(lib.save(&s, s.resume, true).is_err());
    let fresh = lib.session("Harbor").unwrap();
    assert!(lib.bookmarks(&fresh).unwrap().is_empty());
    assert!(!fresh.started);
    drop(lib);
    let db = proton_base_rs::rusqlite::Connection::open(dir.join("library.sqlite3")).unwrap();
    db.execute_batch(
        "BEGIN; INSERT INTO pending_delete VALUES(2); DELETE FROM archive WHERE id=2; COMMIT;",
    )
    .unwrap();
    drop(db);
    let lib = Library::open(dir).unwrap();
    assert!(!dir.join("2.cbz").exists());
    assert!(source.exists());
    assert_eq!(lib.shelf().unwrap(), ["Harbor"]);
}

#[test]
fn progress_fields_track_the_saved_place() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let mut lib = Library::open(dir).unwrap();
    import(&mut lib, dir, "Harbor 001.cbz", &["01.jpg", "02.jpg"]);
    import(&mut lib, dir, "Harbor 002.cbz", &["01.jpg", "02.jpg"]);
    let s = lib.session("Harbor").unwrap();
    assert!(!s.started);
    assert_eq!(s.updated, 0);
    assert!(s.added > 0);
    assert_eq!(s.pages(s.resume.release), 2);
    assert_eq!(s.percent(s.resume), 25);
    let second = s.turn(s.turn(s.resume, true).unwrap(), true).unwrap();
    assert_eq!(s.chapter(second), Some(1));
    assert_eq!(s.percent(second), 75);
    lib.save(&s, second, true).unwrap();
    let s = lib.session("Harbor").unwrap();
    assert!(s.started);
    assert!(s.updated > 0);
    assert_eq!(s.resume, second);
}

#[test]
fn read_marks_and_finishing() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let mut lib = Library::open(dir).unwrap();
    import(&mut lib, dir, "Harbor v01.cbz", &["c1 1.jpg", "c2 1.jpg"]);
    import(&mut lib, dir, "Harbor c3.cbz", &["1.jpg", "2.jpg"]);
    let s = lib.session("Harbor").unwrap();
    assert!(!s.finished && !s.chapter_read(0) && !s.release_read(0));
    // A volume carries its chapters with it.
    let keys = s.release_keys(0);
    assert_eq!(keys, ["f:Harbor v01.cbz", "c:1", "c:2"]);
    lib.mark_items("Harbor", &keys, true).unwrap();
    let s = lib.session("Harbor").unwrap();
    assert!(s.release_read(0) && s.chapter_read(1) && !s.chapter_read(2));
    // Reaching the last page finishes the series, and paging back keeps it so.
    let end = read_app::Position {
        release: 1,
        page: 1,
    };
    lib.save(&s, end, true).unwrap();
    lib.save(&s, s.resume, true).unwrap();
    let s = lib.session("Harbor").unwrap();
    assert!(s.finished && s.chapter_read(2) && s.release_read(1));
    // A new file is something to read again.
    import(&mut lib, dir, "Harbor c4.cbz", &["1.jpg"]);
    let s = lib.session("Harbor").unwrap();
    assert!(!s.finished && s.started);
    lib.mark_series("Harbor", true).unwrap();
    assert!(lib.session("Harbor").unwrap().chapter_read(3));
    lib.mark_series("Harbor", false).unwrap();
    let s = lib.session("Harbor").unwrap();
    assert!(!s.started && !s.finished && !s.chapter_read(0));
}

#[test]
fn pdfs_are_stored_and_paged_but_not_decoded() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let mut lib = Library::open(dir).unwrap();
    let file = tempfile::NamedTempFile::new_in(dir).unwrap();
    assert!(
        lib.import("Harbor", "Harbor v1.pdf", file.path(), 0)
            .is_err()
    );
    lib.import("Harbor", "Harbor v1.pdf", file.path(), 3)
        .unwrap();
    let s = lib.session("Harbor").unwrap();
    assert_eq!(s.pages(0), 3);
    assert!(s.pdf(0).unwrap().exists());
    assert!(s.read(s.resume).unwrap().is_empty());
    let last = s.turn(s.turn(s.resume, true).unwrap(), true).unwrap();
    assert_eq!(s.turn(last, true), None);
    lib.save(&s, last, false).unwrap();
    assert!(lib.session("Harbor").unwrap().finished);
}

/// The schema and rows of a 0.4.0 library.
#[test]
fn a_library_from_0_4_keeps_its_place_and_bookmarks() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    {
        let mut lib = Library::open(dir).unwrap();
        import(&mut lib, dir, "Harbor c1.cbz", &["1.jpg", "2.jpg", "3.jpg"]);
        let s = lib.session("Harbor").unwrap();
        let second = s.turn(s.resume, true).unwrap();
        lib.save(&s, second, false).unwrap();
        lib.set_bookmark(&s, second, true).unwrap();
    }
    let db = proton_base_rs::rusqlite::Connection::open(dir.join("library.sqlite3")).unwrap();
    db.execute_batch(
        "ALTER TABLE archive DROP COLUMN added; DROP TABLE seen; DROP TABLE finished; PRAGMA user_version=2;",
    )
    .unwrap();
    drop(db);
    let lib = Library::open(dir).unwrap();
    let s = lib.session("Harbor").unwrap();
    assert_eq!((s.resume.page, s.rtl, s.added), (1, false, 1));
    assert_eq!(lib.bookmarks(&s).unwrap(), [s.resume]);
}

/// Android forbids apps to link files. Another file system refuses the same call.
#[cfg(target_os = "linux")]
#[test]
fn an_import_copies_where_links_are_refused() {
    let library = tempfile::tempdir().unwrap();
    let elsewhere = tempfile::tempdir_in("/dev/shm").unwrap();
    let probe = elsewhere.path().join("probe");
    std::fs::write(&probe, b"").unwrap();
    assert!(std::fs::hard_link(&probe, library.path().join("probe")).is_err());

    let mut lib = Library::open(library.path()).unwrap();
    import(&mut lib, elsewhere.path(), "Harbor v01.cbz", &["01.jpg"]);
    let session = lib.session("Harbor").unwrap();
    assert_eq!(session.read(session.resume).unwrap(), b"01.jpg");
}
