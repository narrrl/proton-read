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
    lib.import("Harbor", name, tmp.path()).unwrap();
    assert!(lib.import("Harbor", name, tmp.path()).is_err());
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
    assert!(lib.import("Broken", "bad.cbz", file.path()).is_err());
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
    lib.import("Other", "Harbor c1.cbz", &source).unwrap();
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
