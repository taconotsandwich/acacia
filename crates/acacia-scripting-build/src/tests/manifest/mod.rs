
use super::*;
use std::fs;
use tempfile::TempDir;

fn make_temp_project() -> TempDir {
    tempfile::tempdir().expect("failed to create temp dir")
}

fn write(dir: &Path, name: &str, content: &str) {
    fs::write(dir.join(name), content).expect("failed to write file");
}

fn remove(dir: &Path, name: &str) {
    fs::remove_file(dir.join(name)).expect("failed to remove file");
}

#[test]
fn test_fresh_build_creates_manifest() {
    let tmp = make_temp_project();
    write(tmp.path(), "Game.cs", "class Game {}");

    let manifest = CSharpManifest::new(tmp.path());
    assert!(
        manifest.is_stale().unwrap(),
        "no cache yet -- must be stale"
    );

    manifest.save().unwrap();
    assert!(
        !manifest.is_stale().unwrap(),
        "just saved -- must not be stale"
    );
}

#[test]
fn test_no_change_not_stale() {
    let tmp = make_temp_project();
    write(tmp.path(), "Game.cs", "class Game {}");
    write(tmp.path(), "Game.csproj", "<Project />");

    let manifest = CSharpManifest::new(tmp.path());
    manifest.save().unwrap();

    assert!(!manifest.is_stale().unwrap());
}

#[test]
fn test_modified_file_is_stale() {
    let tmp = make_temp_project();
    write(tmp.path(), "Game.cs", "class Game {}");

    let manifest = CSharpManifest::new(tmp.path());
    manifest.save().unwrap();

    write(tmp.path(), "Game.cs", "class Game { void Start() {} }");

    assert!(manifest.is_stale().unwrap());
}

#[test]
fn test_new_file_is_stale() {
    let tmp = make_temp_project();
    write(tmp.path(), "Game.cs", "class Game {}");

    let manifest = CSharpManifest::new(tmp.path());
    manifest.save().unwrap();

    write(tmp.path(), "Player.cs", "class Player {}");

    assert!(manifest.is_stale().unwrap());
}

#[test]
fn test_deleted_file_is_stale() {
    let tmp = make_temp_project();
    write(tmp.path(), "Game.cs", "class Game {}");
    write(tmp.path(), "Player.cs", "class Player {}");

    let manifest = CSharpManifest::new(tmp.path());
    manifest.save().unwrap();

    remove(tmp.path(), "Player.cs");

    assert!(manifest.is_stale().unwrap());
}
