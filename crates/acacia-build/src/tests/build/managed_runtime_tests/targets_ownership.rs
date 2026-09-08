#[cfg(unix)]
#[test]
fn coreclr_injection_preserves_symlinked_receipt_target() {
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join(".acacia");
    std::fs::create_dir(&state).unwrap();
    let user_file = dir.path().join("user.txt");
    let user_contents = b"user data, not a build receipt";
    std::fs::write(&user_file, user_contents).unwrap();
    let receipt = state.join("managed-targets.lock");
    std::os::unix::fs::symlink(&user_file, &receipt).unwrap();

    assert!(inject_source_generator_targets(&dir.path().join("Game.csproj")).is_err());

    assert_eq!(std::fs::read(&user_file).unwrap(), user_contents);
    assert!(std::fs::symlink_metadata(&receipt).unwrap().is_symlink());
    assert!(!dir.path().join("Directory.Build.targets").exists());
}

#[cfg(unix)]
#[test]
fn coreclr_injection_preserves_symlinked_state_directory_contents() {
    let dir = tempfile::tempdir().unwrap();
    let user_directory = tempfile::tempdir().unwrap();
    let receipt = user_directory.path().join("managed-targets.lock");
    let user_contents = b"user data in another directory";
    std::fs::write(&receipt, user_contents).unwrap();
    std::os::unix::fs::symlink(user_directory.path(), dir.path().join(".acacia")).unwrap();

    assert!(inject_source_generator_targets(&dir.path().join("Game.csproj")).is_err());

    assert_eq!(std::fs::read(&receipt).unwrap(), user_contents);
    assert!(std::fs::symlink_metadata(dir.path().join(".acacia"))
        .unwrap()
        .is_symlink());
    assert!(!dir.path().join("Directory.Build.targets").exists());
}

#[test]
fn coreclr_injection_preserves_hardlinked_receipt_target() {
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join(".acacia");
    std::fs::create_dir(&state).unwrap();
    let user_file = dir.path().join("user.txt");
    let user_contents = b"user data with a second name";
    std::fs::write(&user_file, user_contents).unwrap();
    let receipt = state.join("managed-targets.lock");
    std::fs::hard_link(&user_file, &receipt).unwrap();

    assert!(inject_source_generator_targets(&dir.path().join("Game.csproj")).is_err());

    assert_eq!(std::fs::read(&user_file).unwrap(), user_contents);
    assert_eq!(std::fs::read(&receipt).unwrap(), user_contents);
    assert!(!dir.path().join("Directory.Build.targets").exists());
}
