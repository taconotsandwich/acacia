use super::*;

#[test]
fn macos_defaults_to_macos() {
    let host = detect_host_platform("macos", "aarch64").unwrap();

    assert_eq!(host.target(None).unwrap(), (TargetPlatform::MacOs, true));
}

#[test]
fn linux_distribution_detection_matches_install_policy() {
    let steamos = detect_linux_target("ID=holo\n").unwrap();
    let fedora = detect_linux_target("ID=rocky\nID_LIKE=\"rhel centos fedora\"\n").unwrap();
    let ubuntu = detect_linux_target("ID=linuxmint\nID_LIKE=\"ubuntu debian\"\n").unwrap();

    assert_eq!(steamos, TargetPlatform::SteamOs);
    assert_eq!(fedora, TargetPlatform::Fedora);
    assert_eq!(ubuntu, TargetPlatform::Ubuntu);
}

#[test]
fn explicit_linux_target_overrides_detected_distribution() {
    let host = HostPlatform::Linux;

    assert_eq!(
        host.target(Some(TargetPlatform::Ubuntu)).unwrap(),
        (TargetPlatform::Ubuntu, false)
    );
}

#[test]
fn cross_os_targets_are_rejected() {
    let err = HostPlatform::MacOs
        .target(Some(TargetPlatform::Ubuntu))
        .unwrap_err();
    assert!(err.contains("must be built on a Linux host"));

    let err = HostPlatform::Linux
        .target(Some(TargetPlatform::MacOs))
        .unwrap_err();
    assert!(err.contains("must be built on Apple Silicon macOS"));
}

#[test]
fn unsupported_linux_distribution_is_clear() {
    let err = detect_linux_target("ID=arch\n").unwrap_err();

    assert!(err.contains("unsupported Linux distribution 'arch'"));
}
