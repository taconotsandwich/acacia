use super::*;

#[test]
fn quarantine_restores_an_entry_replaced_after_validation() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("acacia");
    let expected = temp.path().join("transaction");
    let foreign = temp.path().join("foreign");
    std::os::unix::fs::symlink(&foreign, &path).unwrap();

    let error = take_expected_symlink(&path, &expected, "1-1", "remove").unwrap_err();

    assert!(error.contains("concurrently changed command path"));
    assert_eq!(fs::read_link(&path).unwrap(), foreign);
    assert!(fs::symlink_metadata(temp.path().join(".acacia.remove-1-1")).is_err());

    fs::remove_file(&path).unwrap();
    fs::write(&path, b"foreign-file").unwrap();
    let error = take_expected_symlink(&path, &expected, "1-2", "remove").unwrap_err();
    assert!(error.contains("concurrently changed command path"));
    assert_eq!(fs::read(&path).unwrap(), b"foreign-file");
}
