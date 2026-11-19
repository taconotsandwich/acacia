use super::*;

#[test]
fn test_bundle_macos_missing_executable() {
    let dir = tempfile::tempdir().unwrap();
    let previous = dir.path().join("TestGame.app/previous.txt");
    std::fs::create_dir_all(previous.parent().unwrap()).unwrap();
    std::fs::write(&previous, "last-good").unwrap();
    let exe = dir.path().join("nonexistent");
    let result = bundle_macos(dir.path(), "TestGame", &exe, None, None, None, &|| false);
    assert!(result.is_err());
    assert_eq!(std::fs::read_to_string(previous).unwrap(), "last-good");
}

#[test]
fn test_bundle_windows_missing_executable() {
    let dir = tempfile::tempdir().unwrap();
    let previous = dir.path().join("TestGame/previous.txt");
    std::fs::create_dir_all(previous.parent().unwrap()).unwrap();
    std::fs::write(&previous, "last-good").unwrap();
    let exe = dir.path().join("nonexistent");
    let result = bundle_windows(dir.path(), "TestGame", &exe, None, &|| false);
    assert!(result.is_err());
    assert_eq!(std::fs::read_to_string(previous).unwrap(), "last-good");
}

#[test]
fn test_bundle_linux_missing_executable() {
    let dir = tempfile::tempdir().unwrap();
    let previous = dir.path().join("TestGame/previous.txt");
    std::fs::create_dir_all(previous.parent().unwrap()).unwrap();
    std::fs::write(&previous, "last-good").unwrap();
    let exe = dir.path().join("nonexistent");
    let result = bundle_linux(dir.path(), "TestGame", &exe, None);
    assert!(result.is_err());
    assert_eq!(std::fs::read_to_string(previous).unwrap(), "last-good");
}
