use super::*;

#[test]
fn filesystem_backend_rejects_parent_traversal() {
    let dir = tempfile::tempdir().unwrap();
    let backend = FilesystemBackend::new(dir.path());
    let err = backend.write("../slot.bin", b"bad").unwrap_err();
    assert!(matches!(err, PersistenceError::InvalidKey(_)));
}

#[test]
fn filesystem_backend_lists_nested_keys() {
    let dir = tempfile::tempdir().unwrap();
    let backend = FilesystemBackend::new(dir.path());
    backend.write("saves/slot_0.bin", b"zero").unwrap();
    backend.write("saves/slot_1.bin", b"one").unwrap();
    backend.write("options.bin", b"options").unwrap();

    let keys = backend.list_keys("saves/").unwrap();
    assert_eq!(keys, vec!["saves/slot_0.bin", "saves/slot_1.bin"]);
}
