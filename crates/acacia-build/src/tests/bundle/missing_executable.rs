use super::*;
use crate::bundle_test_paths::{bundle_paths, project_manifest};
use crate::platform::TargetPlatform;

#[test]
fn test_bundle_macos_missing_executable() {
    let dir = tempfile::tempdir().unwrap();
    let previous = dir.path().join("TestGame.app/previous.txt");
    std::fs::create_dir_all(previous.parent().unwrap()).unwrap();
    std::fs::write(&previous, "last-good").unwrap();
    let paths = bundle_paths(dir.path(), TargetPlatform::MacOS, "TestGame", dir.path());
    let result = bundle_macos(&paths, &project_manifest(dir.path()), None, None, None, &|| false);
    assert!(result.is_err());
    assert_eq!(std::fs::read_to_string(previous).unwrap(), "last-good");
}

#[test]
fn test_bundle_windows_missing_executable() {
    let dir = tempfile::tempdir().unwrap();
    let previous = dir.path().join("TestGame/previous.txt");
    std::fs::create_dir_all(previous.parent().unwrap()).unwrap();
    std::fs::write(&previous, "last-good").unwrap();
    let paths = bundle_paths(dir.path(), TargetPlatform::Windows, "TestGame", dir.path());
    let result = bundle_windows(&paths, &project_manifest(dir.path()), None, &|| false);
    assert!(result.is_err());
    assert_eq!(std::fs::read_to_string(previous).unwrap(), "last-good");
}

#[test]
fn test_bundle_linux_missing_executable() {
    let dir = tempfile::tempdir().unwrap();
    let previous = dir.path().join("TestGame/previous.txt");
    std::fs::create_dir_all(previous.parent().unwrap()).unwrap();
    std::fs::write(&previous, "last-good").unwrap();
    let paths = bundle_paths(dir.path(), TargetPlatform::Linux, "TestGame", dir.path());
    let result = bundle_linux(&paths, &project_manifest(dir.path()), None);
    assert!(result.is_err());
    assert_eq!(std::fs::read_to_string(previous).unwrap(), "last-good");
}
