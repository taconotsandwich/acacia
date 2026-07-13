use super::*;

#[test]
fn build_targets_are_filtered_by_enabled_platform_packages() {
    let temp = tempfile::tempdir().unwrap();
    write_package_test_project(
        temp.path(),
        &[
            "acacia-platform-build",
            "acacia-platform-macos",
            "acacia-platform-android",
            "acacia-platform-web",
        ],
    );

    let targets = enabled_build_targets_for_project(temp.path()).unwrap();
    let tokens = targets
        .iter()
        .map(|target| target.token)
        .collect::<Vec<_>>();
    assert_eq!(tokens, vec!["macos", "android", "web"]);
    assert!(!tokens.contains(&"linux"));
    assert_eq!(
        build_target_for_project(temp.path(), 0).unwrap().label,
        "macOS"
    );
    assert!(
        build_target_for_project(temp.path(), 1)
            .unwrap()
            .run_supported
    );
    assert!(
        build_target_for_project(temp.path(), 2)
            .unwrap()
            .run_supported
    );
}
