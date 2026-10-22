use super::*;

#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, PermissionsExt};

#[cfg(unix)]
#[test]
fn a_session_runtime_directory_holds_the_acacia_directory() {
    assert_eq!(
        location(Some("/run/user/1000".into()), "/tmp".into(), 1000),
        PathBuf::from("/run/user/1000/acacia")
    );
}

#[cfg(unix)]
#[test]
fn without_an_absolute_session_directory_each_user_gets_one_under_temp() {
    for session in [None, Some("".into()), Some("relative/run".into())] {
        assert_eq!(
            location(session, "/tmp".into(), 1000),
            PathBuf::from("/tmp/acacia-1000")
        );
    }
}

#[cfg(unix)]
#[test]
fn a_missing_directory_is_created_for_this_user_alone() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("acacia");

    ensure_private(&dir, current_user()).unwrap();

    let metadata = std::fs::symlink_metadata(&dir).unwrap();
    assert!(metadata.is_dir());
    assert_eq!(metadata.uid(), current_user());
    assert_eq!(metadata.mode() & 0o777, 0o700);
    ensure_private(&dir, current_user()).expect("an existing private directory is reused");
}

#[cfg(unix)]
#[test]
fn a_directory_other_users_can_enter_is_refused() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("acacia");
    std::fs::create_dir(&dir).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o750)).unwrap();

    let error = ensure_private(&dir, current_user()).unwrap_err();

    assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
    assert!(
        error.to_string().contains("accessible to other users"),
        "{error}"
    );
}

#[cfg(unix)]
#[test]
fn a_directory_another_user_owns_is_refused() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("acacia");

    let error = ensure_private(&dir, current_user().wrapping_add(1)).unwrap_err();

    assert!(
        error.to_string().contains("owned by another user"),
        "{error}"
    );
}

#[cfg(unix)]
#[test]
fn a_symlink_or_file_in_its_place_is_refused() {
    let temp = tempfile::tempdir().unwrap();
    let target = temp.path().join("elsewhere");
    std::fs::create_dir(&target).unwrap();
    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o700)).unwrap();
    let link = temp.path().join("linked");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    let file = temp.path().join("file");
    std::fs::write(&file, b"").unwrap();

    for path in [link, file] {
        let error = ensure_private(&path, current_user()).unwrap_err();
        assert!(error.to_string().contains("is not a directory"), "{error}");
    }
}

#[test]
fn each_project_gets_a_short_socket_name_of_its_own() {
    let temp = tempfile::tempdir().unwrap();
    let first = temp.path().join("first");
    let second = temp.path().join("second");
    std::fs::create_dir(&first).unwrap();
    std::fs::create_dir(&second).unwrap();

    let name = editor_control_socket_name(&first);
    assert!(
        name.starts_with("editor-") && name.ends_with(".sock"),
        "{name}"
    );
    assert_eq!(name.len(), "editor-".len() + 16 + ".sock".len(), "{name}");
    assert_eq!(name, editor_control_socket_name(&first.join(".")));
    assert_ne!(name, editor_control_socket_name(&second));
}

#[test]
fn the_editor_control_socket_lives_in_the_runtime_directory() {
    assert_eq!(
        editor_control_socket(),
        runtime_dir().join(EDITOR_CONTROL_SOCKET)
    );
}

#[test]
fn only_editor_sockets_are_listed_in_name_order() {
    let temp = tempfile::tempdir().unwrap();
    for name in [
        "editor-b.sock",
        "editor-a.sock",
        "frames.ring",
        "editor-c.txt",
    ] {
        std::fs::write(temp.path().join(name), b"").unwrap();
    }

    assert_eq!(
        editor_control_sockets(temp.path()).unwrap(),
        [
            temp.path().join("editor-a.sock"),
            temp.path().join("editor-b.sock")
        ]
    );
    assert!(editor_control_sockets(&temp.path().join("missing"))
        .unwrap()
        .is_empty());
}
