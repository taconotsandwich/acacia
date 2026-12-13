// Coverage for loader validation error paths not exercised elsewhere:
// world-UUID collision, cyclic hierarchies, 2D transform validation,
// node-name rules, and the `load_node` root-count guard. Every error path
// must leave the world unspawned.

use alloc::format;
use alloc::string::ToString;

#[cfg(feature = "dimension-3d")]
use glam::{Quat, Vec3};
#[cfg(feature = "dimension-3d")]
use uuid::Uuid;

use crate::error::NodeError;
#[cfg(feature = "dimension-3d")]
use crate::load::NodeRootPlacement;
use crate::load::components::load_node;
use crate::load::format::parse_node_file;
#[cfg(feature = "dimension-3d")]
use crate::load::instantiate::instantiate_node_asset;
#[cfg(feature = "dimension-3d")]
use crate::plugin::NodeDimension;
use crate::registry::NodeComponentRegistry;
#[cfg(feature = "dimension-3d")]
use acacia_ecs::Disabled;
use acacia_ecs::World;
use acacia_ecs::hierarchy::{Children, Parent};
#[cfg(feature = "dimension-3d")]
use acacia_ecs::transform3d::{GlobalTransform3D, LocalTransform3D};

fn setup_world() -> World {
    let mut world = World::new();
    #[cfg(feature = "dimension-3d")]
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    #[cfg(feature = "dimension-3d")]
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    world
}

#[cfg(feature = "dimension-3d")]
#[test]
fn malformed_script_fields_are_rejected_before_spawning() {
    let registry = NodeComponentRegistry::new();
    let mut world = setup_world();
    let node = Uuid::parse_str("00000000-0000-0000-0000-000000000010").unwrap();
    let toml_str = &*format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Malformed Script"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Root"
order = 0
dimension = "3d"
scripts = {{ "game.Malformed" = 7 }}

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#
    );

    let result = load_node(&mut world, &registry, toml_str);
    assert!(matches!(
        result,
        Err(NodeError::InvalidScriptFields {
            node: actual,
            script
        }) if actual == node && script == "game.Malformed"
    ));
    assert_eq!(world.alive_count(), 0);
}

#[cfg(feature = "dimension-3d")]
#[test]
fn malformed_reserved_script_metadata_is_rejected_before_spawning() {
    let registry = NodeComponentRegistry::new();
    let mut world = setup_world();
    let node = Uuid::parse_str("00000000-0000-0000-0000-000000000010").unwrap();
    let toml_str = &*format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Malformed Script Metadata"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Root"
order = 0
dimension = "3d"

[node.scripts."game.Malformed"]
__acacia = 7

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#
    );

    let result = load_node(&mut world, &registry, toml_str);
    assert!(matches!(
        result,
        Err(NodeError::InvalidScriptMetadata {
            node: actual,
            script,
            message
        }) if actual == node
            && script == "game.Malformed"
            && message.contains("__acacia metadata must be a table")
    ));
    assert_eq!(world.alive_count(), 0);
}

#[cfg(feature = "dimension-3d")]
#[test]
fn malformed_script_enabled_metadata_is_rejected_before_spawning() {
    let registry = NodeComponentRegistry::new();
    let mut world = setup_world();
    let node = Uuid::parse_str("00000000-0000-0000-0000-000000000010").unwrap();
    let toml_str = &*format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Malformed Script Enabled Metadata"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Root"
order = 0
dimension = "3d"

[node.scripts."game.Malformed".__acacia]
enabled = "no"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#
    );

    let result = load_node(&mut world, &registry, toml_str);
    assert!(matches!(
        result,
        Err(NodeError::InvalidScriptMetadata {
            node: actual,
            script,
            message
        }) if actual == node
            && script == "game.Malformed"
            && message.contains("__acacia.enabled metadata must be a boolean")
    ));
    assert_eq!(world.alive_count(), 0);
}

#[cfg(all(not(feature = "scripting"), feature = "dimension-3d"))]
#[test]
fn script_data_requires_the_scripting_capability() {
    let registry = NodeComponentRegistry::new();
    let mut world = setup_world();
    let node = Uuid::parse_str("00000000-0000-0000-0000-000000000010").unwrap();
    let toml_str = &*format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Unavailable Script Host"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Root"
order = 0
dimension = "3d"

[node.scripts."game.Player"]
enabled = true

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#
    );

    let result = load_node(&mut world, &registry, toml_str);
    assert!(matches!(
        result,
        Err(NodeError::UnclaimedScriptFields {
            node: actual,
            script
        }) if actual == node && script == "game.Player"
    ));
    assert_eq!(world.alive_count(), 0);
}

/// A node UUID that collides with an entity already in the world is rejected
/// (the collision-with-existing-world branch, distinct from in-file dupes).
#[cfg(feature = "dimension-3d")]
#[test]
fn world_uuid_collision_rejected() {
    let registry = NodeComponentRegistry::new();
    let mut world = setup_world();

    let uuid = Uuid::parse_str("00000000-0000-0000-0000-000000000010").unwrap();
    let existing = world.spawn();
    world.assign_specific_id(existing, uuid);

    let toml_str = &*format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Collision Test"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Dup"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#
    );

    let result = load_node(&mut world, &registry, toml_str);
    assert!(matches!(result, Err(NodeError::DuplicateUuid(u)) if u == uuid));
    // Only the pre-existing entity remains; nothing was spawned.
    assert_eq!(world.alive_count(), 1);
}

/// A parent cycle (A -> B -> A) has no root, so topological sort drops nodes
/// and the loader reports a cyclic/unreachable hierarchy.
#[cfg(feature = "dimension-3d")]
#[test]
fn cyclic_hierarchy_rejected() {
    let registry = NodeComponentRegistry::new();
    let mut world = setup_world();
    let toml_str = &*format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Cycle Test"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "A"
order = 0
dimension = "3d"
parent = "00000000-0000-0000-0000-000000000020"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[[node]]
id = "00000000-0000-0000-0000-000000000020"
name = "B"
order = 1
dimension = "3d"
parent = "00000000-0000-0000-0000-000000000010"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#
    );

    let result = load_node(&mut world, &registry, toml_str);
    assert!(matches!(result, Err(NodeError::CyclicInstance(_))));
    assert_eq!(world.alive_count(), 0);
}

/// Non-finite component in a `[node.transform_2d]` position is rejected
/// during the typed transform parse.
#[cfg(feature = "dimension-2d")]
#[test]
fn non_finite_2d_position_rejected() {
    let registry = NodeComponentRegistry::new();
    let mut world = setup_world();
    let toml_str = &*format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Bad 2D Position"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Sprite"
order = 0
dimension = "2d"

[node.transform_2d]
position = [inf, 0.0]
rotation = 0.0
scale = [1.0, 1.0]
"#
    );

    let result = load_node(&mut world, &registry, toml_str);
    assert!(matches!(
        result,
        Err(NodeError::ComponentDeserialize { message, .. }) if message.contains("position[0]")
    ));
    assert_eq!(world.alive_count(), 0);
}

/// A non-finite `[node.transform_2d]` rotation scalar is rejected.
#[cfg(feature = "dimension-2d")]
#[test]
fn non_finite_2d_rotation_rejected() {
    let registry = NodeComponentRegistry::new();
    let mut world = setup_world();
    let toml_str = &*format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Bad 2D Rotation"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Sprite"
order = 0
dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = nan
scale = [1.0, 1.0]
"#
    );

    let result = load_node(&mut world, &registry, toml_str);
    assert!(matches!(
        result,
        Err(NodeError::ComponentDeserialize { message, .. })
            if message.contains("rotation must be finite")
    ));
    assert_eq!(world.alive_count(), 0);
}
