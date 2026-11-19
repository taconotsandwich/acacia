use std::io::Write;

use super::*;

#[cfg(windows)]
mod windows;

#[test]
fn a_private_file_holds_what_its_user_writes() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("token.json");

    create_private_file(&path)
        .unwrap()
        .write_all(b"secret")
        .unwrap();

    assert_eq!(std::fs::read(&path).unwrap(), b"secret");
}

#[test]
fn an_existing_file_is_never_taken_over() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("token.json");
    std::fs::write(&path, b"planted").unwrap();

    let error = create_private_file(&path).unwrap_err();

    assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(std::fs::read(&path).unwrap(), b"planted");
}

#[cfg(unix)]
#[test]
fn on_unix_only_the_owner_may_read_or_write() {
    use std::os::unix::fs::PermissionsExt;

    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("token.json");

    create_private_file(&path).unwrap();

    let mode = std::fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}
