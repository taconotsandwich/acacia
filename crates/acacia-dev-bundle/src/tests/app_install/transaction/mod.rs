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

#[test]
fn commit_failure_leaves_the_previous_application_owned() {
    let root = tempfile::tempdir().unwrap();
    let layout = Layout::resolve(Some(root.path()), None, TargetPlatform::MacOs).unwrap();
    let _lock = layout.lock().unwrap();
    fs::create_dir(&layout.payload).unwrap();
    let receipt = Receipt::for_directory(&layout.payload, None, None).unwrap();
    fs::write(&layout.receipt, receipt.text()).unwrap();
    let mut transaction = Transaction::new(&layout).unwrap();
    let staged = transaction.directory.join("new.app");
    fs::create_dir(&staged).unwrap();
    transaction.replace(&layout.payload, Some(staged));
    transaction.replace(
        &layout.receipt,
        Some(transaction.directory.join("missing-file")),
    );
    assert!(transaction.commit().is_err());
    assert!(layout.installed().unwrap().is_some());
}

#[test]
fn commit_failure_undoes_command_links() {
    let root = tempfile::tempdir().unwrap();
    let layout = Layout::resolve(Some(root.path()), None, TargetPlatform::MacOs).unwrap();
    let _lock = layout.lock().unwrap();
    let created = root.path().join("created");
    let removed = root.path().join("removed");
    std::os::unix::fs::symlink("/installed/acacia", &removed).unwrap();
    let mut transaction = Transaction::new(&layout).unwrap();
    transaction.link(&created, Path::new("/installed/acacia"));
    transaction.unlink(&removed, Path::new("/installed/acacia"));
    transaction.replace(
        &layout.receipt,
        Some(transaction.directory.join("missing-file")),
    );
    assert!(transaction.commit().is_err());
    assert!(fs::symlink_metadata(&created).is_err());
    assert_eq!(
        fs::read_link(&removed).unwrap(),
        Path::new("/installed/acacia")
    );
}

#[test]
fn a_link_never_replaces_what_is_already_there() {
    let root = tempfile::tempdir().unwrap();
    let layout = Layout::resolve(Some(root.path()), None, TargetPlatform::MacOs).unwrap();
    let _lock = layout.lock().unwrap();
    let command = root.path().join("acacia");
    fs::write(&command, "appeared during the operation").unwrap();
    let mut transaction = Transaction::new(&layout).unwrap();
    transaction.link(&command, Path::new("/installed/acacia"));
    assert!(transaction.commit().is_err());
    assert_eq!(
        fs::read_to_string(&command).unwrap(),
        "appeared during the operation"
    );
}
