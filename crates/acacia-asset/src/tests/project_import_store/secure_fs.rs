use super::*;

#[test]
fn publication_opens_a_confined_file_with_the_access_needed_for_flushing() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("object");
    std::fs::write(&source, b"immutable bytes").unwrap();
    let file =
        open_confined_regular_file(directory.path(), &source, "object", FileAccess::Flush).unwrap();
    file.sync_all().unwrap();
    assert_eq!(std::fs::read(source).unwrap(), b"immutable bytes");
}
