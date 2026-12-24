use acacia_script_cs::StatusCode;
use acacia_script_cs::ffi::script::acacia_script_harness_uninstall;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::access::read_world;

use crate::test_world::{acacia_script_harness_install, acacia_test_world_install, acacia_test_world_uninstall};

/// A managed dispatch entry for a harness no script is attached to, which
/// nothing calls.
unsafe extern "C" fn dispatch_nothing(_packet: *mut u8, _packet_len: u32) -> u32 {
    0
}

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

#[test]
fn script_harness_world_is_built_as_a_game_world() {
    // SAFETY: `dispatch_nothing` never unwinds and is callable for the whole process.
    let handle = unsafe { acacia_script_harness_install(Some(dispatch_nothing)) };
    assert_ne!(handle, 0, "{}", peek_last_error());
    let world_plugins = read_world(|world| world.get_resource::<acacia_loader::AssetServer>().is_some());
    assert_eq!(acacia_script_harness_uninstall(handle), StatusCode::Ok);
    assert_eq!(world_plugins, Some(true), "the game's world plugins are installed");
}

#[test]
fn script_harness_install_refuses_a_missing_dispatcher() {
    // SAFETY: a null dispatch entry is refused before anything calls it.
    assert_eq!(unsafe { acacia_script_harness_install(None) }, 0);
    assert!(
        peek_last_error().contains("managed dispatch entry"),
        "{}",
        peek_last_error()
    );
    assert_eq!(read_world(|_| ()), None, "nothing is bound");
}

#[cfg(feature = "acacia-rendering3d")]
#[test]
fn script_harness_world_installs_the_packages_zone_overrides() {
    // SAFETY: as in `script_harness_world_is_built_as_a_game_world`.
    let handle = unsafe { acacia_script_harness_install(Some(dispatch_nothing)) };
    assert_ne!(handle, 0, "{}", peek_last_error());
    let registered = read_world(|world| {
        world
            .resource::<acacia_zone::ZoneOverrideRegistry>()
            .register::<acacia_render3d::ExposureOverride>()
            .is_ok()
    });
    assert_eq!(acacia_script_harness_uninstall(handle), StatusCode::Ok);
    assert_eq!(registered, Some(true));
}

/// The component export reaches the world the install built: a zone, which
/// a 2D world's packages register, lands on a 2D node, and a kind that names
/// no component is refused.
#[cfg(all(feature = "authoring", feature = "dimension-2d"))]
#[test]
fn script_harness_adds_a_component_to_a_node_as_the_editor_does() {
    const ZONE_2D: u32 = 72;
    // SAFETY: as in `script_harness_world_is_built_as_a_game_world`.
    let handle = unsafe { acacia_script_harness_install(Some(dispatch_nothing)) };
    assert_ne!(handle, 0, "{}", peek_last_error());
    let node = acacia_script_cs::ffi::node::acacia_node_create_with_dimension(1);
    let unknown = crate::test_world::acacia_script_harness_add_component(handle, node, u32::MAX);
    let added = crate::test_world::acacia_script_harness_add_component(handle, node, ZONE_2D);
    let error = peek_last_error();
    let zoned = read_world(|world| {
        world
            .get_component::<acacia_zone::Zone2D>(acacia_core::Entity::from(node))
            .is_some()
    });
    assert_eq!(acacia_script_harness_uninstall(handle), StatusCode::Ok);
    assert_eq!(unknown, StatusCode::InvalidArgument);
    assert_eq!(added, StatusCode::Ok, "{error}");
    assert_eq!(zoned, Some(true));
}

/// The component export adds a component at its own defaults.
#[cfg(all(feature = "authoring", feature = "acacia-physics3d"))]
#[test]
fn script_harness_adds_a_rigid_body_at_its_defaults() {
    const RIGIDBODY_3D: u32 = 19;
    // SAFETY: as in `script_harness_world_is_built_as_a_game_world`.
    let handle = unsafe { acacia_script_harness_install(Some(dispatch_nothing)) };
    assert_ne!(handle, 0, "{}", peek_last_error());
    let node = acacia_script_cs::ffi::node::acacia_node_create_with_dimension(2);
    let added = crate::test_world::acacia_script_harness_add_component(handle, node, RIGIDBODY_3D);
    let error = peek_last_error();
    let body = read_world(|world| {
        world
            .get_component::<acacia_physics3d::Rigidbody3D>(acacia_core::Entity::from(node))
            .map(|body| *body)
    });
    assert_eq!(acacia_script_harness_uninstall(handle), StatusCode::Ok);
    assert_eq!(added, StatusCode::Ok, "{error}");
    assert_eq!(body, Some(Some(acacia_physics3d::Rigidbody3D::default())));
}

#[cfg(feature = "acacia-tweening")]
#[test]
fn script_harness_world_installs_the_tween_package_as_a_game_does() {
    // SAFETY: as in `script_harness_world_is_built_as_a_game_world`.
    let handle = unsafe { acacia_script_harness_install(Some(dispatch_nothing)) };
    assert_ne!(handle, 0, "{}", peek_last_error());
    let installed = read_world(|world| world.get_resource::<acacia_tween::Tween>().is_some());
    assert_eq!(acacia_script_harness_uninstall(handle), StatusCode::Ok);
    assert_eq!(installed, Some(true));
}
