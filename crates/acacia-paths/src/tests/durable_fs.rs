use super::*;

#[test]
fn publication_flushes_a_directory_and_replaces_an_existing_file() {
    let directory = tempfile::tempdir().unwrap();
    sync_directory(directory.path()).unwrap();
    let source = directory.path().join("staged");
    let destination = directory.path().join("published");
    std::fs::write(&source, b"new bytes").unwrap();
    std::fs::write(&destination, b"old bytes").unwrap();
    rename(&source, &destination).unwrap();
    assert!(!source.exists());
    assert_eq!(std::fs::read(destination).unwrap(), b"new bytes");
}

#[test]
fn atomic_write_creates_parent_dirs_replaces_existing_and_cleans_staging() {
    let directory = tempfile::tempdir().unwrap();
    let destination = directory.path().join("nested").join("payload.bin");
    atomic_write(&destination, b"first").unwrap();
    atomic_write(&destination, b"second").unwrap();
    assert_eq!(std::fs::read(&destination).unwrap(), b"second");
    let leftovers: Vec<_> = std::fs::read_dir(destination.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(leftovers, vec!["payload.bin".to_string()]);
}
