//! `#[script(requires(..))]` on the components engine packages register: boot
//! attach adds a missing one at its defaults, ahead of the script.

use acacia_script_fields::PendingScriptFields;
use acacia_script_rs::script::script;

use super::{author, fixture_app, fixtures};
use crate::rust_scripts::{run_native_boot_attach, wire_native_rust_scripts};

#[cfg(feature = "acacia-physics3d")]
#[script(requires(acacia_physics3d::Rigidbody3D))]
#[derive(Default, Clone)]
struct Crate {}

#[cfg(feature = "acacia-terrain3d")]
#[script(requires(acacia_terrain_runtime::TerrainStreamingSource))]
#[derive(Default, Clone)]
struct Explorer {}

#[cfg(feature = "acacia-physics3d")]
#[test]
fn a_script_brings_the_rigid_body_it_requires() {
    let _guard = fixtures::lock_fixtures();
    let mut app = fixture_app();
    app.add_plugin(acacia_physics3d_rapier::PhysicsPlugin3D);
    wire_native_rust_scripts(&mut app).unwrap();
    PendingScriptFields::register(&mut app.world);
    let entity = author(&mut app, "acacia_runtime::Crate", &[]);

    run_native_boot_attach(&mut app).unwrap();

    assert_eq!(
        app.world
            .get_component::<acacia_physics3d::Rigidbody3D>(entity)
            .as_deref(),
        Some(&acacia_physics3d::Rigidbody3D::default())
    );
}

#[cfg(feature = "acacia-terrain3d")]
#[test]
fn a_script_brings_the_terrain_streaming_source_it_requires() {
    use acacia_terrain_runtime::TerrainStreamingSource;

    let _guard = fixtures::lock_fixtures();
    let mut app = fixture_app();
    app.world
        .register_component::<TerrainStreamingSource>("TerrainStreamingSource");
    let mut components = acacia_node::NodeComponentRegistry::new();
    acacia_terrain_runtime::register_terrain_descriptor(&mut components);
    app.world.insert_resource(components);
    wire_native_rust_scripts(&mut app).unwrap();
    PendingScriptFields::register(&mut app.world);
    let entity = author(&mut app, "acacia_runtime::Explorer", &[]);

    run_native_boot_attach(&mut app).unwrap();

    assert!(app.world.get_component::<TerrainStreamingSource>(entity).is_some());
}
