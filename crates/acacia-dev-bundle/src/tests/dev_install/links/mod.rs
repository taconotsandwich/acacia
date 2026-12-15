use super::*;

#[test]
fn quarantine_restores_an_entry_replaced_after_validation() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("acacia");
    let expected = temp.path().join("transaction");
    let foreign = temp.path().join("foreign");
    std::os::unix::fs::symlink(&foreign, &path).unwrap();

    let error = take_expected_symlink(&path, &expected, "1-1", "remove").unwrap_err();

    assert!(
        matches!(
            error,
            InstallError::ConcurrentlyChangedCommand {
                label: "refusing to alter a concurrently changed command path",
                path: ref err_path,
            } if *err_path == path
        ),
        "{error}"
    );
    assert_eq!(fs::read_link(&path).unwrap(), foreign);
    assert!(fs::symlink_metadata(temp.path().join(".acacia.remove-1-1")).is_err());

    fs::remove_file(&path).unwrap();
    fs::write(&path, b"foreign-file").unwrap();
    let error = take_expected_symlink(&path, &expected, "1-2", "remove").unwrap_err();
    assert!(
        matches!(
            error,
            InstallError::ConcurrentlyChangedCommand {
                label: "refusing to alter a concurrently changed command path",
                path: ref err_path,
            } if *err_path == path
        ),
        "{error}"
    );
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
    assert!(matches!(err, InstallError::IncompleteLinkRollbackState), "{err}");

    std::os::unix::fs::symlink(&current, &link).unwrap();
    restore_links(&[snapshot], &[LinkState::Symlink(current)], "1-2").unwrap();
    assert_eq!(fs::read_link(&link).unwrap(), previous);
}

#[test]
fn link_state_tells_missing_links_from_paths_that_cannot_be_inspected() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("file");
    fs::write(&file, b"not a directory").unwrap();
    let target = temp.path().join("target");
    let link = temp.path().join("link");
    std::os::unix::fs::symlink(&target, &link).unwrap();

    assert_eq!(
        read_link_state(&temp.path().join("absent")).unwrap(),
        LinkState::Missing
    );
    assert_eq!(read_link_state(&file).unwrap(), LinkState::Other);
    assert_eq!(read_link_state(&link).unwrap(), LinkState::Symlink(target));
    let under_file = file.join("acacia");
    let err = read_link_state(&under_file).unwrap_err();
    assert!(
        matches!(
            err,
            InstallError::Io {
                action: "inspect",
                ref path,
                ..
            } if *path == under_file
        ),
        "{err}"
    );
}

#[test]
fn create_symlink_links_a_new_path_and_refuses_an_existing_one() {
    let temp = tempfile::tempdir().unwrap();
    let target = temp.path().join("target");
    let link = temp.path().join("acacia");

    create_symlink(&target, &link).unwrap();
    assert_eq!(fs::read_link(&link).unwrap(), target);

    let err = create_symlink(&temp.path().join("other"), &link).unwrap_err();
    assert!(
        matches!(
            err,
            InstallError::IoTransfer {
                action: "link",
                prep: "to",
                ref first,
                ..
            } if *first == link
        ),
        "{err}"
    );
    assert_eq!(fs::read_link(&link).unwrap(), target);
}
