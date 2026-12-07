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

#[test]
fn restore_links_reverts_added_and_replaced_links_and_rejects_incomplete_state() {
    let temp = tempfile::tempdir().unwrap();
    let link = temp.path().join("acacia");
    let previous = temp.path().join("old-acacia");
    let current = temp.path().join("new-acacia");
    let snapshot = LinkSnapshot {
        name: "acacia".to_string(),
        path: link.clone(),
        state: LinkState::Symlink(previous.clone()),
    };
    let err = restore_links(std::slice::from_ref(&snapshot), &[], "1-1").unwrap_err();
    assert!(err.contains("rollback state is incomplete"), "{err}");

    std::os::unix::fs::symlink(&current, &link).unwrap();
    restore_links(&[snapshot], &[LinkState::Symlink(current)], "1-2").unwrap();
    assert_eq!(fs::read_link(&link).unwrap(), previous);
}
