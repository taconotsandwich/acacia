use super::*;
use crate::resolve_engine_packages;

#[test]
fn web_platform_is_package_gated_and_runnable() {
    let resolved = resolve_engine_packages(["acacia-platform-web"]).unwrap();
    let targets = enabled_platform_build_targets(&resolved);
    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0].token, "web");
    assert_eq!(targets[0].package_id, "acacia-platform-web");
    assert!(targets[0].run_supported);
    assert!(resolved.contains(PLATFORM_BUILD_PACKAGE));
}

#[test]
fn bare_platform_is_package_gated_and_not_runnable() {
    let target = platform_build_target("bare").unwrap();
    assert_eq!(target.package_id, "acacia-platform-bare");
    assert!(!target.run_supported);

    let resolved = resolve_engine_packages([target.package_id]).unwrap();
    assert_eq!(enabled_platform_build_targets(&resolved), [target]);
    assert!(resolved.contains(PLATFORM_BUILD_PACKAGE));
}
