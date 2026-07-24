// Coverage for loader validation error paths not exercised elsewhere:
// world-UUID collision, cyclic hierarchies, 2D transform validation,
// node-name rules, and the `load_node` root-count guard. Every error path
// must leave the world unspawned.

use super::*;
use crate::registry::NodeComponentRegistry;
use acacia_ecs::hierarchy::{Children, Parent};
#[cfg(feature = "dimension-3d")]
use acacia_ecs::transform3d::{GlobalTransform3D, LocalTransform3D};
use acacia_ecs::{Disabled, DisabledByParent, World};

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
    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Malformed Script"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Root"
order = 0
dimension = "3d"
scripts = { "game.Malformed" = 7 }

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;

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
    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Malformed Script Metadata"
format_version = 1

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
"#;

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
    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Malformed Script Enabled Metadata"
format_version = 1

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
"#;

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
    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Unavailable Script Host"
format_version = 1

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
"#;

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

    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Collision Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Dup"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;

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
    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Cycle Test"
format_version = 1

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
"#;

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
    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Bad 2D Position"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Sprite"
order = 0
dimension = "2d"

[node.transform_2d]
position = [inf, 0.0]
rotation = 0.0
scale = [1.0, 1.0]
"#;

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
    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Bad 2D Rotation"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Sprite"
order = 0
dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = nan
scale = [1.0, 1.0]
"#;

    let result = load_node(&mut world, &registry, toml_str);
    assert!(matches!(
        result,
        Err(NodeError::ComponentDeserialize { message, .. })
            if message.contains("rotation must be finite")
    ));
    assert_eq!(world.alive_count(), 0);
}

/// `.` and `..` are reserved node names.
#[cfg(feature = "dimension-3d")]
#[test]
fn name_dot_rejected() {
    let registry = NodeComponentRegistry::new();
    let mut world = setup_world();
    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Dot Name Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "."
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;

    let result = load_node(&mut world, &registry, toml_str);
    assert!(matches!(
        result,
        Err(NodeError::ComponentDeserialize { component, message })
            if component == "Name" && message.contains("cannot be")
    ));
    assert_eq!(world.alive_count(), 0);
}

/// A control character in a node name is rejected.
#[cfg(feature = "dimension-3d")]
#[test]
fn name_control_char_rejected() {
    let registry = NodeComponentRegistry::new();
    let mut world = setup_world();
    // The TOML basic string decodes "\n" to a literal newline (control char).
    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Control Char Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Bad\nName"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;

    let result = load_node(&mut world, &registry, toml_str);
    assert!(matches!(
        result,
        Err(NodeError::ComponentDeserialize { component, message })
            if component == "Name" && message.contains("control character")
    ));
    assert_eq!(world.alive_count(), 0);
}

/// A node name longer than 256 bytes is rejected.
#[cfg(feature = "dimension-3d")]
#[test]
fn name_too_long_rejected() {
    let registry = NodeComponentRegistry::new();
    let mut world = setup_world();
    let long_name = "a".repeat(257);
    let toml_str = format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Long Name Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "{long_name}"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#
    );

    let result = load_node(&mut world, &registry, &toml_str);
    assert!(matches!(
        result,
        Err(NodeError::ComponentDeserialize { component, message })
            if component == "Name" && message.contains("256")
    ));
    assert_eq!(world.alive_count(), 0);
}

#[cfg(feature = "dimension-3d")]
#[test]
fn load_node_allows_multiple_world_roots() {
    let registry = NodeComponentRegistry::new();
    let mut world = setup_world();
    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Two Roots Test"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "RootA"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[[node]]
id = "00000000-0000-0000-0000-000000000020"
name = "RootB"
order = 1
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;

    let result = load_node(&mut world, &registry, toml_str).unwrap();
    assert_eq!(result.root_entities.len(), 2);
    assert_eq!(result.all_entities.len(), 2);
    assert_eq!(world.alive_count(), 2);
    assert!(result
        .root_entities
        .iter()
        .all(|entity| world.get_component::<Parent>(*entity).is_none()));
}

#[cfg(feature = "dimension-3d")]
#[test]
fn load_node_propagates_disabled_markers() {
    let mut registry = NodeComponentRegistry::new();
    crate::plugin::register_disabled_node_descriptor(&mut registry);
    let mut world = setup_world();
    world.register_component::<Disabled>("Disabled");
    world.register_component::<DisabledByParent>("DisabledByParent");
    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Disabled Tree"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Parent"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components."acacia.core.Disabled"]

[[node]]
id = "00000000-0000-0000-0000-000000000020"
name = "Child"
parent = "00000000-0000-0000-0000-000000000010"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;

    load_node(&mut world, &registry, toml_str).unwrap();
    let parent = world
        .lookup_by_id(Uuid::parse_str("00000000-0000-0000-0000-000000000010").unwrap())
        .unwrap();
    let child = world
        .lookup_by_id(Uuid::parse_str("00000000-0000-0000-0000-000000000020").unwrap())
        .unwrap();

    assert!(world.get_component::<Disabled>(parent).is_some());
    assert!(world
        .get_component::<DisabledByParent>(child)
        .is_some_and(|state| state.0));
    assert!(!world.is_active_in_hierarchy(child));
}

#[cfg(feature = "dimension-3d")]
#[test]
fn load_node_rejects_short_disabled_component_key() {
    let mut registry = NodeComponentRegistry::new();
    crate::plugin::register_disabled_node_descriptor(&mut registry);
    let mut world = setup_world();
    world.register_component::<Disabled>("Disabled");
    world.register_component::<DisabledByParent>("DisabledByParent");
    let toml_str = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Short Disabled"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Node"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components.Disabled]
"#;

    let err = load_node(&mut world, &registry, toml_str)
        .expect_err("short Disabled component key must be rejected");
    assert!(matches!(err, NodeError::UnknownComponent(component) if component == "Disabled"));
    assert_eq!(world.alive_count(), 0);
}

/// Every loaded entity carries a dimension marker matching the authored
/// `dimension` key. A single file cannot mix dimensions, so the 2D and 3D
/// cases load from separate files into one world.
#[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
#[test]
fn loaded_nodes_carry_authored_dimension_markers() {
    use acacia_ecs::transform2d::{GlobalTransform2D, LocalTransform2D};

    let registry = NodeComponentRegistry::new();
    let mut world = setup_world();
    // The 2D transform-propagation pass materializes GlobalTransform2D, so the
    // world must know both 2D transform types before loading a 2D node.
    world.register_component::<LocalTransform2D>("LocalTransform2D");
    world.register_component::<GlobalTransform2D>("GlobalTransform2D");

    let toml_3d = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "Tree3D"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Root3D"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;
    let toml_2d = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000002"
name = "Tree2D"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000020"
name = "Root2D"
order = 0
dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]
"#;

    load_node(&mut world, &registry, toml_3d).unwrap();
    load_node(&mut world, &registry, toml_2d).unwrap();

    let root_3d = world
        .lookup_by_id(Uuid::parse_str("00000000-0000-0000-0000-000000000010").unwrap())
        .unwrap();
    let root_2d = world
        .lookup_by_id(Uuid::parse_str("00000000-0000-0000-0000-000000000020").unwrap())
        .unwrap();

    assert_eq!(
        crate::plugin::node_dimension(&world, root_3d),
        Some(NodeDimension::D3)
    );
    assert_eq!(
        crate::plugin::node_dimension(&world, root_2d),
        Some(NodeDimension::D2)
    );
}

/// A world set up to load 2D nodes: the 2D propagation pass materializes
/// `GlobalTransform2D`, so both 2D transform types must be registered.
fn setup_world_2d() -> World {
    #[cfg(feature = "dimension-2d")]
    use acacia_ecs::transform2d::{GlobalTransform2D, LocalTransform2D};
    let mut world = setup_world();
    #[cfg(feature = "dimension-2d")]
    world.register_component::<LocalTransform2D>("LocalTransform2D");
    #[cfg(feature = "dimension-2d")]
    world.register_component::<GlobalTransform2D>("GlobalTransform2D");
    world
}
