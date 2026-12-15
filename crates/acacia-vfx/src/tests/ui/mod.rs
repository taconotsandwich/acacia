use std::collections::HashMap;

use acacia_app::{App, MinimalPlugins};
use acacia_ecs::Name;
use acacia_ui_api::UiAuthoringEntryKind;
use acacia_ui_mount::{UIMountedExtensions, UIPackageRegistry};

use super::*;
use crate::VfxPlugin;
use crate::authoring::{
    VFX_AUTHORING_OWNER, VFX_AUTHORING_SCHEMA_VERSION, VFX_RUNTIME_EXTENSION, vfx_authoring_fragment,
};

#[test]
fn vfx_authoring_fragment_declares_element_and_camera_attribute() {
    let fragment = vfx_authoring_fragment();
    assert_eq!(fragment.owner().as_str(), VFX_AUTHORING_OWNER);
    assert_eq!(fragment.schema_version(), VFX_AUTHORING_SCHEMA_VERSION);
    assert_eq!(
        fragment.runtime_extension().map(|key| key.as_str()),
        Some(VFX_RUNTIME_EXTENSION)
    );
    assert!(
        fragment
            .entries()
            .iter()
            .any(|entry| entry.kind() == UiAuthoringEntryKind::Element && entry.name() == "acacia-vfx")
    );
    assert!(
        fragment
            .entries()
            .iter()
            .any(|entry| entry.kind() == UiAuthoringEntryKind::Attribute && entry.name() == "camera")
    );
}

#[test]
fn vfx_plugin_registers_ui_package_and_extension() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(VfxPlugin);

    let registry = app.world.resource::<UIPackageRegistry>();
    let package = registry
        .get(VFX_AUTHORING_OWNER)
        .expect("VfxPlugin registers UI package descriptor");
    assert_eq!(package.schema_version, VFX_AUTHORING_SCHEMA_VERSION);
    assert_eq!(package.runtime_extension.as_deref(), Some(VFX_RUNTIME_EXTENSION));

    assert!(
        app.world
            .resource::<UIMountedExtensions>()
            .contains(VFX_RUNTIME_EXTENSION),
        "VfxPlugin registers VfxUIExtension"
    );
}

#[test]
fn resolve_camera_target_matches_name_deterministically_or_entity_bits() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    let world = &mut app.world;
    world.register_component::<Name>("Name");
    let first = world.spawn();
    world.add_component(first, Name::new("vfx_cam"));
    let second = world.spawn();
    world.add_component(second, Name::new("vfx_cam"));
    let unnamed = world.spawn();

    let (named_lo, named_hi) = if entity_bits(first) < entity_bits(second) {
        (first, second)
    } else {
        (second, first)
    };

    let mut targets = HashMap::new();
    targets.insert(named_lo, 111);
    targets.insert(named_hi, 222);
    targets.insert(unnamed, 333);

    assert_eq!(resolve_camera_target(world, &targets, "vfx_cam"), Some(111));
    assert_eq!(resolve_camera_target(world, &targets, " vfx_cam "), Some(111));
    assert_eq!(
        resolve_camera_target(world, &targets, &entity_bits(unnamed).to_string()),
        Some(333)
    );
    assert_eq!(resolve_camera_target(world, &targets, ""), None);
    assert_eq!(resolve_camera_target(world, &targets, "missing"), None);

    targets.insert(named_lo, 0);
    assert_eq!(resolve_camera_target(world, &targets, "vfx_cam"), Some(222));
}
