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
