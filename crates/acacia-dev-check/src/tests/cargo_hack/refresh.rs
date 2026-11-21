use super::*;
use std::time::{Duration, UNIX_EPOCH};

fn set_modified(path: &Path, seconds: u64) {
    fs::OpenOptions::new()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(UNIX_EPOCH + Duration::from_secs(seconds))
        .unwrap();
}

#[test]
fn refresh_copies_changed_or_missing_files_and_prunes_stale_files_and_empty_directories() {
    let root = tempfile::tempdir().unwrap();
    let temporary = tempfile::tempdir().unwrap();
    let source = temporary.path().join("copy");
    let mut paths = BTreeSet::from([
        "changed.rs".to_owned(),
        "nested/unchanged.rs".to_owned(),
        "resized.rs".to_owned(),
        "missing.rs".to_owned(),
        "deleted/file.rs".to_owned(),
        "untracked.rs".to_owned(),
    ]);
    for relative in &paths {
        write(root.path(), relative, "first\n");
        set_modified(&root.path().join(relative), 100);
    }
    refresh_source(root.path(), &source, &paths).unwrap();
    let mut unchanged = fs::OpenOptions::new();
    unchanged.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Deny replacement, so the refresh must retain this nested file.
        unchanged.share_mode(1);
    }
    let unchanged = unchanged.open(source.join("nested/unchanged.rs")).unwrap();
    let before = unchanged.metadata().unwrap();

    write(root.path(), "changed.rs", "other\n");
    set_modified(&root.path().join("changed.rs"), 200);
    write(root.path(), "resized.rs", "different size\n");
    set_modified(&root.path().join("resized.rs"), 100);
    fs::remove_file(source.join("missing.rs")).unwrap();
    fs::remove_file(root.path().join("deleted/file.rs")).unwrap();
    paths.remove("untracked.rs");
    write(&source, "stale/nested/file", "left by a previous row\n");
    fs::create_dir_all(source.join("empty/nested")).unwrap();

    refresh_source(root.path(), &source, &paths).unwrap();
    for relative in ["changed.rs", "resized.rs", "missing.rs"] {
        assert_eq!(
            fs::read(source.join(relative)).unwrap(),
            fs::read(root.path().join(relative)).unwrap()
        );
        assert_eq!(
            fs::metadata(source.join(relative))
                .unwrap()
                .modified()
                .unwrap(),
            fs::metadata(root.path().join(relative))
                .unwrap()
                .modified()
                .unwrap()
        );
    }
    let after = fs::metadata(source.join("nested/unchanged.rs")).unwrap();
    assert_eq!(
        fs::read(source.join("nested/unchanged.rs")).unwrap(),
        b"first\n"
    );
    assert_eq!(before.modified().unwrap(), after.modified().unwrap());
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        assert_eq!(before.ino(), after.ino());
        assert_eq!(before.ctime(), after.ctime());
        assert_eq!(before.ctime_nsec(), after.ctime_nsec());
    }
    for relative in ["deleted", "untracked.rs", "stale", "empty", REFRESH_MARKER] {
        assert!(!source.join(relative).exists(), "{relative}");
    }
    assert!(root.path().join("untracked.rs").is_file());
}

#[test]
fn refresh_compares_all_manifests_and_lockfiles_even_with_matching_size_and_mtime() {
    let root = tempfile::tempdir().unwrap();
    let temporary = tempfile::tempdir().unwrap();
    let source = temporary.path().join("copy");
    let paths = BTreeSet::from([
        "Cargo.toml".to_owned(),
        "nested/Cargo.toml".to_owned(),
        "Cargo.lock".to_owned(),
        "nested/Cargo.lock".to_owned(),
    ]);
    for relative in &paths {
        write(root.path(), relative, "name = 'source'\n");
        set_modified(&root.path().join(relative), 100);
    }
    refresh_source(root.path(), &source, &paths).unwrap();
    for relative in &paths {
        write(&source, relative, "name = 'edited'\n");
        set_modified(&source.join(relative), 100);
        assert_eq!(
            fs::metadata(source.join(relative)).unwrap().len(),
            fs::metadata(root.path().join(relative)).unwrap().len()
        );
    }

    refresh_source(root.path(), &source, &paths).unwrap();
    for relative in &paths {
        assert_eq!(
            fs::read(source.join(relative)).unwrap(),
            fs::read(root.path().join(relative)).unwrap()
        );
        assert_eq!(
            fs::metadata(source.join(relative))
                .unwrap()
                .modified()
                .unwrap(),
            fs::metadata(root.path().join(relative))
                .unwrap()
                .modified()
                .unwrap()
        );
    }
}

#[test]
fn an_unfinished_refresh_marker_forces_a_full_fresh_copy() {
    let root = tempfile::tempdir().unwrap();
    let temporary = tempfile::tempdir().unwrap();
    let source = temporary.path().join("copy");
    let paths = BTreeSet::from(["file.rs".to_owned()]);
    write(root.path(), "file.rs", "first\n");
    set_modified(&root.path().join("file.rs"), 100);
    refresh_source(root.path(), &source, &paths).unwrap();
    // An ordinary file with matching metadata would otherwise be retained.
    write(&source, "file.rs", "other\n");
    set_modified(&source.join("file.rs"), 100);
    write(&source, REFRESH_MARKER, "");

    refresh_source(root.path(), &source, &paths).unwrap();
    assert_eq!(fs::read(source.join("file.rs")).unwrap(), b"first\n");
    assert!(!source.join(REFRESH_MARKER).exists());
}

#[test]
fn a_failed_refresh_leaves_its_marker_and_is_rebuilt_on_retry() {
    let root = tempfile::tempdir().unwrap();
    let temporary = tempfile::tempdir().unwrap();
    let source = temporary.path().join("copy");
    let paths = BTreeSet::from(["a.rs".to_owned(), "z.rs".to_owned()]);
    for relative in &paths {
        write(root.path(), relative, "first\n");
        set_modified(&root.path().join(relative), 100);
    }
    refresh_source(root.path(), &source, &paths).unwrap();
    write(&source, "a.rs", "other\n");
    set_modified(&source.join("a.rs"), 100);
    fs::remove_file(root.path().join("z.rs")).unwrap();
    fs::create_dir(root.path().join("z.rs")).unwrap();

    assert!(refresh_source(root.path(), &source, &paths).is_err());
    assert!(source.join(REFRESH_MARKER).is_file());
    fs::remove_dir(root.path().join("z.rs")).unwrap();
    write(root.path(), "z.rs", "fixed\n");
    refresh_source(root.path(), &source, &paths).unwrap();
    assert_eq!(fs::read(source.join("a.rs")).unwrap(), b"first\n");
    assert_eq!(fs::read(source.join("z.rs")).unwrap(), b"fixed\n");
    assert!(!source.join(REFRESH_MARKER).exists());
}

#[test]
fn foreign_copies_are_replaced_instead_of_trusting_their_file_metadata() {
    let root = tempfile::tempdir().unwrap();
    let temporary = tempfile::tempdir().unwrap();
    let source = temporary.path().join("copy");
    let paths = BTreeSet::from(["file.rs".to_owned()]);
    write(root.path(), "file.rs", "first\n");
    set_modified(&root.path().join("file.rs"), 100);
    fs::write(&source, "a file instead of a directory").unwrap();
    refresh_source(root.path(), &source, &paths).unwrap();

    for owner in [None, Some("another checkout")] {
        write(&source, "file.rs", "other\n");
        set_modified(&source.join("file.rs"), 100);
        if let Some(owner) = owner {
            write(&source, OWNER_FILE, owner);
        } else {
            fs::remove_file(source.join(OWNER_FILE)).unwrap();
        }
        refresh_source(root.path(), &source, &paths).unwrap();
        assert_eq!(fs::read(source.join("file.rs")).unwrap(), b"first\n");
        assert!(!source.join(REFRESH_MARKER).exists());
    }
}

#[cfg(unix)]
#[test]
fn refresh_replaces_symlinked_copies_and_children_without_touching_their_targets() {
    let root = tempfile::tempdir().unwrap();
    let temporary = tempfile::tempdir().unwrap();
    let external = tempfile::tempdir().unwrap();
    let source = temporary.path().join("copy");
    let paths = BTreeSet::from(["nested/file.rs".to_owned()]);
    write(root.path(), "nested/file.rs", "first\n");
    write(external.path(), "file.rs", "external\n");
    std::os::unix::fs::symlink(external.path(), &source).unwrap();
    refresh_source(root.path(), &source, &paths).unwrap();
    assert!(!external.path().join("nested").exists());

    fs::remove_dir_all(source.join("nested")).unwrap();
    std::os::unix::fs::symlink(external.path(), source.join("nested")).unwrap();
    refresh_source(root.path(), &source, &paths).unwrap();
    fs::remove_file(source.join("nested/file.rs")).unwrap();
    std::os::unix::fs::symlink(
        external.path().join("file.rs"),
        source.join("nested/file.rs"),
    )
    .unwrap();
    refresh_source(root.path(), &source, &paths).unwrap();
    assert_eq!(fs::read(source.join("nested/file.rs")).unwrap(), b"first\n");
    assert_eq!(
        fs::read(external.path().join("file.rs")).unwrap(),
        b"external\n"
    );
}
