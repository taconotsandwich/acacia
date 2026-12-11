use super::*;

#[test]
fn default_min_os_version_matches_platform_constants() {
    assert_eq!(default_min_os_version("macos"), Some(MACOS_MIN_OS_VERSION));
    assert_eq!(default_min_os_version("ios"), Some(IOS_MIN_OS_VERSION));
    assert_eq!(default_min_os_version("ios-sim"), Some(IOS_MIN_OS_VERSION));
    assert_eq!(default_min_os_version("android"), Some(ANDROID_MIN_OS_VERSION));
    assert_eq!(default_min_os_version("linux"), None);
    assert_eq!(default_min_os_version("windows"), None);
    assert_eq!(default_min_os_version("web"), None);
    assert_eq!(default_min_os_version("bare"), None);
}

#[test]
fn platform_min_os_versions_keep_expected_floors() {
    assert_eq!(MACOS_MIN_OS_VERSION, "13.0");
    assert_eq!(IOS_MIN_OS_VERSION, "26.0");
    assert_eq!(ANDROID_MIN_OS_VERSION, "26");
}
