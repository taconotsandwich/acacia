use super::refresh_cargo_lock;
use std::fs;

const ORIGINAL: &str = "version = 3\n[[package]]\nname = \"rustls\"\nversion = \"0.23.44\"\n";
const UPDATED: &str = "version = 3\n[[package]]\nname = \"rustls\"\nversion = \"0.23.45\"\n";

#[test]
fn an_engine_dependency_update_refreshes_the_generated_lock() {
    let temp = tempfile::tempdir().unwrap();
    let engine_lock = temp.path().join("engine.lock");
    let generated = temp.path().join("source");
    fs::create_dir(&generated).unwrap();
    let cargo_lock = generated.join("Cargo.lock");
    fs::write(&engine_lock, ORIGINAL).unwrap();
    fs::write(&cargo_lock, "old cache without a seed receipt").unwrap();
    refresh_cargo_lock(&engine_lock, &generated).unwrap();
    assert_eq!(fs::read_to_string(&cargo_lock).unwrap(), ORIGINAL);

    fs::write(&engine_lock, UPDATED).unwrap();
    refresh_cargo_lock(&engine_lock, &generated).unwrap();
    assert_eq!(fs::read_to_string(&cargo_lock).unwrap(), UPDATED);
}

#[test]
fn an_unchanged_engine_preserves_project_resolutions_and_recreates_a_missing_lock() {
    let temp = tempfile::tempdir().unwrap();
    let engine_lock = temp.path().join("engine.lock");
    let generated = temp.path().join("source");
    fs::create_dir(&generated).unwrap();
    let cargo_lock = generated.join("Cargo.lock");
    fs::write(&engine_lock, ORIGINAL).unwrap();
    refresh_cargo_lock(&engine_lock, &generated).unwrap();
    let resolved =
        format!("{ORIGINAL}[[package]]\nname = \"project-script\"\nversion = \"0.1.0\"\n");
    fs::write(&cargo_lock, &resolved).unwrap();
    refresh_cargo_lock(&engine_lock, &generated).unwrap();
    assert_eq!(fs::read_to_string(&cargo_lock).unwrap(), resolved);

    fs::remove_file(&cargo_lock).unwrap();
    refresh_cargo_lock(&engine_lock, &generated).unwrap();
    assert_eq!(fs::read_to_string(&cargo_lock).unwrap(), ORIGINAL);
}
