use std::{fs, os::unix::fs::PermissionsExt};

use super::seed_cargo_lock;

#[test]
fn a_read_only_engine_lockfile_seeds_a_lockfile_cargo_can_update() {
    let temp = tempfile::tempdir().unwrap();
    let engine = temp.path().join("engine");
    let source = temp.path().join("source");
    fs::create_dir(&engine).unwrap();
    fs::create_dir(&source).unwrap();
    fs::write(engine.join("Cargo.lock"), "version = 4\n").unwrap();
    fs::set_permissions(engine.join("Cargo.lock"), fs::Permissions::from_mode(0o444)).unwrap();

    seed_cargo_lock(&engine, &source).unwrap();

    let lock = source.join("Cargo.lock");
    assert_eq!(fs::read_to_string(&lock).unwrap(), "version = 4\n");
    assert_ne!(
        fs::metadata(&lock).unwrap().permissions().mode() & 0o200,
        0,
        "Cargo must be able to update the editor image lockfile"
    );
}
