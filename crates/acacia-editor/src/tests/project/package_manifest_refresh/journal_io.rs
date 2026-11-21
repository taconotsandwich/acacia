use super::*;

#[test]
fn open_file_identity_accepts_the_same_file_and_hard_links() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("journal");
    let alias = directory.path().join("journal-link");
    std::fs::write(&path, b"journal contents").unwrap();
    let file = open_regular_file(&path, "open journal").unwrap();

    validate_open_file_identity(&path, &file, "validate journal").unwrap();
    std::fs::hard_link(&path, &alias).unwrap();
    validate_open_file_identity(&alias, &file, "validate journal hard link").unwrap();
}

#[test]
fn open_file_identity_rejects_an_identical_replacement() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("journal");
    let retired = directory.path().join("original-journal");
    let contents = b"identical journal contents";
    std::fs::write(&path, contents).unwrap();
    let file = open_regular_file(&path, "open journal").unwrap();

    std::fs::rename(&path, &retired).unwrap();
    std::fs::write(&path, contents).unwrap();
    assert_eq!(
        std::fs::read(&path).unwrap(),
        std::fs::read(&retired).unwrap()
    );
    let error = validate_open_file_identity(&path, &file, "validate journal").unwrap_err();
    assert!(error.contains("path changed while it was open"), "{error}");
}
