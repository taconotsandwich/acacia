
use super::*;

#[test]
fn lock_path_replacement_after_open_fails_identity_validation() {
    let directory = tempfile::tempdir().expect("lock directory");
    let lock = directory.path().join(".writer.lock");
    let opened_name = directory.path().join("opened-lock");
    let replacement = directory.path().join("replacement-lock");
    std::fs::write(&lock, b"opened").expect("write opened lock");
    std::fs::write(&replacement, b"replacement").expect("write replacement lock");

    let error = open_lock_file_with_hook(&lock, || {
        std::fs::rename(&lock, &opened_name).expect("retain opened inode");
        std::fs::rename(&replacement, &lock).expect("replace lock pathname");
    })
    .expect_err("different pathname inode must fail closed");

    assert!(error.to_string().contains("changed while it was opened"));
    assert_eq!(
        std::fs::read(&opened_name).expect("opened inode bytes"),
        b"opened"
    );
    assert_eq!(
        std::fs::read(&lock).expect("replacement bytes"),
        b"replacement"
    );
}
