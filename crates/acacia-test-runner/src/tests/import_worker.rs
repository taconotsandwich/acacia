use super::*;

#[test]
fn staging_onto_own_path_leaves_bytes_unchanged() {
    let directory = tempfile::tempdir().unwrap();
    let worker = directory.path().join("acacia-import-worker");
    let expected = b"import-worker-binary-bytes";
    fs::write(&worker, expected).unwrap();

    stage_import_worker_to(&worker, &worker);
    assert_eq!(fs::read(&worker).unwrap(), expected);

    let alias = directory.path().join("./acacia-import-worker");
    stage_import_worker_to(&worker, &alias);
    assert_eq!(fs::read(&worker).unwrap(), expected);
}

#[test]
fn staging_to_different_path_copies_bytes() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source-worker");
    let destination = directory.path().join("staged-worker");
    let expected = b"new-import-worker-bytes";
    fs::write(&source, expected).unwrap();

    stage_import_worker_to(&source, &destination);
    assert_eq!(fs::read(&destination).unwrap(), expected);

    let updated = b"updated-import-worker-bytes";
    fs::write(&source, updated).unwrap();
    stage_import_worker_to(&source, &destination);
    assert_eq!(fs::read(&destination).unwrap(), updated);
}
