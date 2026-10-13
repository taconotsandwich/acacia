use super::*;
use crate::target_platform::TargetPlatform;

#[test]
fn commit_failure_restores_every_previous_file() {
    let root = tempfile::tempdir().unwrap();
    let layout = Layout::resolve(Some(root.path()), None, TargetPlatform::MacOs).unwrap();
    let _lock = layout.lock().unwrap();
    fs::create_dir(&layout.payload).unwrap();
    fs::write(layout.payload.join("old-binary"), "old release").unwrap();
    fs::write(&layout.receipt, "old receipt").unwrap();
    let mut transaction = Transaction::new(&layout).unwrap();
    let staged = transaction.directory.join("new.app");
    fs::create_dir(&staged).unwrap();
    fs::write(staged.join("new-binary"), "new release").unwrap();
    transaction.replace(&layout.payload, Some(staged));
    transaction.replace(
        &layout.receipt,
        Some(transaction.directory.join("missing-file")),
    );
    assert!(transaction.commit().is_err());
    assert_eq!(
        fs::read_to_string(layout.payload.join("old-binary")).unwrap(),
        "old release"
    );
    assert!(!layout.payload.join("new-binary").exists());
    assert_eq!(fs::read_to_string(&layout.receipt).unwrap(), "old receipt");
}
