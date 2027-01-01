//! Editor Play with the 3D physics package linked: bodies fall, the
//! controlled clock drives physics ticks, and live edits keep the pose Play
//! gave a body.

use acacia_app::App;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_ecs::Transform3D;
use acacia_editor_play::{PlayError, PlayModeBackend, PlaySessionStart};
use acacia_editor_runtime::{
    ControlledClock, RuntimePlayBackend,
    test_support::{write_test_manifest, write_test_setting},
};
use acacia_node::{NodeFile, create_node, save_world_node};
use acacia_physics3d::{Collider3D, ColliderShape3D, Rigidbody3D};
use uuid::Uuid;

mod apply_authoring;
mod clock;
mod enter_hooks;
mod stepping;

/// The packages this Play host links.
const LINKED: &[&str] = &["acacia-physics3d"];

/// The editor's node runtime with the 3D physics package installed, as Play
/// runs it for a project that enables that package.
fn physics_app() -> App {
    let mut app = RuntimePlayBackend::build_app();
    app.add_plugin(acacia_physics3d_rapier::PhysicsPlugin3D);
    app
}

/// Build a valid one-node world with a dynamic body dropped from `start_y`,
/// by spawning into a temp world and serializing it. Going through
/// `save_world_node` guarantees the `NodeFile` uses the exact on-disk schema
/// (component descriptor keys + payload wrapping) rather than hand-authored
/// TOML.
fn falling_body_world(start_y: f32) -> NodeFile {
    let mut app = physics_app();
    let entity = create_node(&mut app.world, acacia_node::NodeDimension::D3);
    app.world.assign_id(entity);
    app.world.add_component(entity, Rigidbody3D::default());
    app.world.add_component(
        entity,
        Collider3D::default().with_shape(ColliderShape3D::Sphere { radius: 0.5 }),
    );
    if let Some(mut transform) = app.world.get_component_mut::<Transform3D>(entity) {
        let position = transform.local_position().to_glam().with_y(start_y);
        transform.set_local_position(position.to_script());
    }
    save_world_node(&app.world, Uuid::new_v4(), "FallingWorld", &[entity]).expect("world should serialize")
}

fn physics_project() -> tempfile::TempDir {
    let project = tempfile::tempdir().unwrap();
    write_test_manifest(project.path(), LINKED, "");
    project
}

fn body_y(world: &NodeFile) -> f32 {
    world.nodes[0].transform_3d.as_ref().unwrap().position[1]
}
