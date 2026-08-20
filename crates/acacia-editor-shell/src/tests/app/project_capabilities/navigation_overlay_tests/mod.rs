
use super::*;

#[test]
fn navigation_overlay_requires_navigation_and_3d_rendering() {
    let navigation_only =
        acacia_engine_packages::resolve_engine_packages(["acacia-navigation3d"]).unwrap();
    assert!(!packages_support_navigation_overlay(&navigation_only));

    let supported = acacia_engine_packages::resolve_engine_packages([
        "acacia-navigation3d",
        "acacia-rendering3d",
    ])
    .unwrap();
    assert!(packages_support_navigation_overlay(&supported));
}
