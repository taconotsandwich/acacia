use acacia_scripting_core::ffi::access::read_world;

use crate::test_world::{acacia_test_world_install, acacia_test_world_uninstall};

#[test]
fn test_world_uninstall_refuses_handles_other_than_the_pinned_world() {
    let handle = acacia_test_world_install();
    assert_ne!(handle, 0);
    assert_eq!(
        acacia_test_world_install(),
        0,
        "a second world on the thread is refused"
    );

    assert!(!acacia_test_world_uninstall(0));
    assert!(!acacia_test_world_uninstall(handle + 1));
    assert!(!acacia_test_world_uninstall(u64::MAX));
    assert!(read_world(|_| ()).is_some(), "refused calls leave the world pinned");

    assert!(acacia_test_world_uninstall(handle));
    assert!(
        !acacia_test_world_uninstall(handle),
        "the handle is stale once its world is freed"
    );
    assert_eq!(read_world(|_| ()), None);
}

#[test]
fn enabled_packages_lists_the_core_package() {
    assert!(
        crate::package_ffi::enabled_packages()
            .iter()
            .any(|id| id == "acacia-core")
    );
}

#[cfg(feature = "acacia-rendering3d")]
#[test]
fn test_world_installs_the_packages_zone_overrides() {
    let handle = acacia_test_world_install();
    assert_ne!(handle, 0);
    let registered = read_world(|world| {
        world
            .resource::<acacia_zone::ZoneOverrideRegistry>()
            .register::<acacia_render3d::ExposureOverride>()
            .is_ok()
    });
    assert!(acacia_test_world_uninstall(handle));
    assert_eq!(registered, Some(true));
}

#[cfg(feature = "acacia-tweening")]
#[test]
fn test_world_leaves_the_tween_capacity_to_the_suite() {
    let handle = acacia_test_world_install();
    assert_ne!(handle, 0);
    let capacity = acacia_tween::TweenCapacity {
        tweens: 2,
        sequences: 2,
        timeline_nodes: 16,
        callbacks: 4,
        pending_notifications: 16,
    };
    let initialized =
        acacia_scripting_core::ffi::access::write_world(|world| acacia_tween::TweenPlugin::initialize(world, capacity));
    assert!(acacia_test_world_uninstall(handle));
    assert_eq!(initialized, Some(Ok(())));
}
