//! Coverage for loader validation error paths not exercised elsewhere:
//! world-UUID collision, cyclic hierarchies, 2D transform validation,
//! node-name rules, and the `load_node` root-count guard. Every error path
//! must leave the world unspawned.

use super::*;
use crate::registry::NodeComponentRegistry;
use acacia_ecs::hierarchy::{Children, Parent};
use acacia_ecs::transform3d::{GlobalTransform3D, LocalTransform3D};
use acacia_ecs::{Disabled, DisabledByParent, World};

fn setup_world() -> World {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    world
}

/// A node UUID that collides with an entity already in the world is rejected
/// (the collision-with-existing-world branch, distinct from in-file dupes).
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
    use acacia_ecs::transform2d::{GlobalTransform2D, LocalTransform2D};
    let mut world = setup_world();
    world.register_component::<LocalTransform2D>("LocalTransform2D");
    world.register_component::<GlobalTransform2D>("GlobalTransform2D");
    world
}

/// A strict file with general/2D/3D nodes loads with the authoritative marker
/// taken from the `dimension` key, and each node carries exactly the
/// transform components its kind dictates: 3D -> LocalTransform3D only, 2D ->
/// LocalTransform2D only, general -> none. The dimensions can't be mixed in
/// one file under the strict edge rule, so they load from separate files.
#[test]
fn dimension_key_is_authoritative_and_sets_components() {
    use acacia_ecs::transform2d::LocalTransform2D as Lt2;

    let registry = NodeComponentRegistry::new();
    let mut world = setup_world_2d();

    let toml_3d = r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000a1"
name = "StrictThree"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000b1"
name = "Root3D"
dimension = "3d"

[node.transform_3d]
position = [1.0, 2.0, 3.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;
    let toml_2d = r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000a2"
name = "StrictTwo"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000b2"
name = "Root2D"
dimension = "2d"

[node.transform_2d]
position = [4.0, 5.0]
rotation = 0.0
scale = [1.0, 1.0]
"#;
    let toml_general = r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000a3"
name = "StrictGeneral"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000b3"
name = "RootGeneral"
dimension = "general"
"#;

    load_node(&mut world, &registry, toml_3d).unwrap();
    load_node(&mut world, &registry, toml_2d).unwrap();
    load_node(&mut world, &registry, toml_general).unwrap();

    let node_3d = world
        .lookup_by_id(Uuid::parse_str("00000000-0000-0000-0000-0000000000b1").unwrap())
        .unwrap();
    let node_2d = world
        .lookup_by_id(Uuid::parse_str("00000000-0000-0000-0000-0000000000b2").unwrap())
        .unwrap();
    let node_general = world
        .lookup_by_id(Uuid::parse_str("00000000-0000-0000-0000-0000000000b3").unwrap())
        .unwrap();

    assert_eq!(
        crate::plugin::node_dimension(&world, node_3d),
        Some(NodeDimension::D3)
    );
    assert!(world.get_component::<LocalTransform3D>(node_3d).is_some());
    assert!(world.get_component::<Lt2>(node_3d).is_none());

    assert_eq!(
        crate::plugin::node_dimension(&world, node_2d),
        Some(NodeDimension::D2)
    );
    assert!(world.get_component::<Lt2>(node_2d).is_some());
    assert!(world.get_component::<LocalTransform3D>(node_2d).is_none());

    // A general node carries no transform component of any kind.
    assert_eq!(
        crate::plugin::node_dimension(&world, node_general),
        Some(NodeDimension::General)
    );
    assert!(world
        .get_component::<LocalTransform3D>(node_general)
        .is_none());
    assert!(world.get_component::<Lt2>(node_general).is_none());
}

/// A node missing the required `dimension` key is a parse error naming
/// the node.
#[test]
fn missing_dimension_rejected() {
    let registry = NodeComponentRegistry::new();
    let mut world = setup_world();
    let toml = r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000c1"
name = "StrictNoDim"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000d1"
name = "Root"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;
    let result = load_node(&mut world, &registry, toml);
    assert!(
        matches!(
            result,
            Err(NodeError::MissingDimension(id))
                if id == Uuid::parse_str("00000000-0000-0000-0000-0000000000d1").unwrap()
        ),
        "expected MissingDimension, got {:?}",
        result
    );
    assert_eq!(world.alive_count(), 0);
}

/// An unknown `dimension` string is rejected loudly rather than silently
/// mishandled.
#[test]
fn unknown_dimension_string_rejected() {
    let registry = NodeComponentRegistry::new();
    let mut world = setup_world();
    let toml = r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000c2"
name = "StrictBadDim"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000d2"
name = "Root"
dimension = "invalid"
"#;
    let result = load_node(&mut world, &registry, toml);
    assert!(
        matches!(
            result,
            Err(NodeError::UnknownDimension { ref value, .. }) if value == "invalid"
        ),
        "expected UnknownDimension, got {:?}",
        result
    );
    assert_eq!(world.alive_count(), 0);
}

/// An unknown `format_version` (above the maximum this build understands) is
/// rejected with a clear error.
#[test]
fn unknown_format_version_rejected() {
    let registry = NodeComponentRegistry::new();
    let mut world = setup_world();
    let toml = r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000c3"
name = "V99"
format_version = 99

[[node]]
id = "00000000-0000-0000-0000-0000000000d3"
name = "Root"
dimension = "3d"
"#;
    let result = load_node(&mut world, &registry, toml);
    assert!(
        matches!(result, Err(NodeError::UnknownFormatVersion(99))),
        "expected UnknownFormatVersion(99), got {:?}",
        result
    );
    assert_eq!(world.alive_count(), 0);
}

/// Each dimension/transform-key disagreement is a parse error:
/// 3d-with-transform_2d, 2d-with-transform_3d, general-with-transform_3d,
/// general-with-transform_2d.
#[test]
fn dimension_transform_disagreement_rejected() {
    let registry = NodeComponentRegistry::new();

    let cases = [
            // dimension key, transform table block
            (
                "3d",
                "[node.transform_2d]\nposition = [0.0, 0.0]\nrotation = 0.0\nscale = [1.0, 1.0]\n",
            ),
            (
                "2d",
                "[node.transform_3d]\nposition = [0.0, 0.0, 0.0]\nrotation = [0.0, 0.0, 0.0, 1.0]\nscale = [1.0, 1.0, 1.0]\n",
            ),
            (
                "general",
                "[node.transform_3d]\nposition = [0.0, 0.0, 0.0]\nrotation = [0.0, 0.0, 0.0, 1.0]\nscale = [1.0, 1.0, 1.0]\n",
            ),
            (
                "general",
                "[node.transform_2d]\nposition = [0.0, 0.0]\nrotation = 0.0\nscale = [1.0, 1.0]\n",
            ),
        ];

    for (dim, transform_block) in cases {
        let mut world = setup_world_2d();
        let toml = format!(
            r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000c4"
name = "StrictMismatch"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000d4"
name = "Root"
dimension = "{dim}"

{transform_block}"#
        );
        let result = load_node(&mut world, &registry, &toml);
        assert!(
            matches!(result, Err(NodeError::DimensionTransformMismatch { .. })),
            "dimension={dim:?} with mismatched transform should be rejected, got {:?}",
            result
        );
        assert_eq!(world.alive_count(), 0, "no entities leaked for dim={dim:?}");
    }
}

/// Strict edge rules at load: a 2D node under a 3D parent, a 3D node
/// under a 2D parent, and a dimensional (3D) node under a general parent are
/// all rejected with `InvalidDimensionEdge`.
#[test]
fn strict_edge_violations_rejected() {
    let registry = NodeComponentRegistry::new();

    // 2D under 3D.
    let toml_2d_under_3d = r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000e1"
name = "Edge2DUnder3D"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000f1"
name = "Parent3D"
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[[node]]
id = "00000000-0000-0000-0000-0000000000f2"
name = "Child2D"
parent = "00000000-0000-0000-0000-0000000000f1"
dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]
"#;

    // 3D under 2D.
    let toml_3d_under_2d = r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000e2"
name = "Edge3DUnder2D"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000f3"
name = "Parent2D"
dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]

[[node]]
id = "00000000-0000-0000-0000-0000000000f4"
name = "Child3D"
parent = "00000000-0000-0000-0000-0000000000f3"
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;

    // Dimensional (3D) under general.
    let toml_3d_under_general = r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000e3"
name = "Edge3DUnderGeneral"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000f5"
name = "ParentGeneral"
dimension = "general"

[[node]]
id = "00000000-0000-0000-0000-0000000000f6"
name = "Child3D"
parent = "00000000-0000-0000-0000-0000000000f5"
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;

    for toml in [toml_2d_under_3d, toml_3d_under_2d, toml_3d_under_general] {
        let mut world = setup_world_2d();
        let result = load_node(&mut world, &registry, toml);
        assert!(
            matches!(result, Err(NodeError::InvalidDimensionEdge { .. })),
            "expected InvalidDimensionEdge, got {:?}",
            result
        );
        assert_eq!(world.alive_count(), 0);
    }
}

/// Strict edge rules at load: a general node under a dimensional parent
/// and a general node under a general parent both load cleanly (a general
/// node's parent may be any kind).
#[test]
fn general_under_any_parent_allowed() {
    let registry = NodeComponentRegistry::new();

    // General under 3D.
    let toml_general_under_3d = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000e10"
name = "GeneralUnder3D"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000f10"
name = "Parent3D"
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[[node]]
id = "00000000-0000-0000-0000-000000000f11"
name = "ChildGeneral"
parent = "00000000-0000-0000-0000-000000000f10"
dimension = "general"
"#;

    // General under general.
    let toml_general_under_general = r#"
[node_file]
id = "00000000-0000-0000-0000-000000000e20"
name = "GeneralUnderGeneral"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000f20"
name = "RootGeneral"
dimension = "general"

[[node]]
id = "00000000-0000-0000-0000-000000000f21"
name = "ChildGeneral"
parent = "00000000-0000-0000-0000-000000000f20"
dimension = "general"
"#;

    let mut world = setup_world();
    load_node(&mut world, &registry, toml_general_under_3d).expect("general under 3D must load");
    let child_general = world
        .lookup_by_id(Uuid::parse_str("00000000-0000-0000-0000-000000000f11").unwrap())
        .unwrap();
    assert_eq!(
        crate::plugin::node_dimension(&world, child_general),
        Some(NodeDimension::General)
    );
    assert!(world
        .get_component::<LocalTransform3D>(child_general)
        .is_none());

    let mut world2 = setup_world();
    load_node(&mut world2, &registry, toml_general_under_general)
        .expect("general under general must load");
    let root_general = world2
        .lookup_by_id(Uuid::parse_str("00000000-0000-0000-0000-000000000f20").unwrap())
        .unwrap();
    let child_general = world2
        .lookup_by_id(Uuid::parse_str("00000000-0000-0000-0000-000000000f21").unwrap())
        .unwrap();
    assert_eq!(
        crate::plugin::node_dimension(&world2, root_general),
        Some(NodeDimension::General)
    );
    assert_eq!(
        crate::plugin::node_dimension(&world2, child_general),
        Some(NodeDimension::General)
    );
}

/// Root placement (`root_transform`) on a general-rooted asset is an explicit
/// error: a general node has no transform to place.
#[test]
fn instantiate_root_transform_on_general_root_rejected() {
    let registry = NodeComponentRegistry::new();
    let mut world = setup_world();
    let toml = r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000aa"
name = "GeneralRoot"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000ba"
name = "Root"
dimension = "general"
"#;
    let result = instantiate_node_asset(
        &mut world,
        &registry,
        toml,
        Some(LocalTransform3D {
            position: Vec3::new(1.0, 2.0, 3.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }),
    );
    assert!(
        matches!(
            result,
            Err(NodeError::InvalidRootPlacement { ref root_kind, .. }) if root_kind == "general"
        ),
        "expected InvalidRootPlacement(general), got {:?}",
        result
    );
    assert_eq!(world.alive_count(), 0);
}

/// Root placement on a 2D-rooted asset is now an explicit error rather than a
/// silent ignore (a 2D placement override is future work, not a silent miss).
#[test]
fn instantiate_root_transform_on_2d_root_rejected() {
    let registry = NodeComponentRegistry::new();
    let mut world = setup_world_2d();
    let toml = r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000ab"
name = "TwoDRoot"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000bb"
name = "Root"
dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]
"#;
    let result = instantiate_node_asset(
        &mut world,
        &registry,
        toml,
        Some(LocalTransform3D {
            position: Vec3::new(1.0, 2.0, 3.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }),
    );
    assert!(
        matches!(
            result,
            Err(NodeError::InvalidRootPlacement { ref root_kind, .. }) if root_kind == "2d"
        ),
        "expected InvalidRootPlacement(2d), got {:?}",
        result
    );
    assert_eq!(world.alive_count(), 0);
}

/// Root placement on a 3D-rooted asset keeps working: the override replaces
/// the root's authored position.
#[test]
fn instantiate_root_transform_on_3d_root_applies() {
    let registry = NodeComponentRegistry::new();
    let mut world = setup_world();
    let toml = r#"
[node_file]
id = "00000000-0000-0000-0000-0000000000ac"
name = "ThreeDRoot"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000bc"
name = "Root"
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#;
    let result = instantiate_node_asset(
        &mut world,
        &registry,
        toml,
        Some(LocalTransform3D {
            position: Vec3::new(5.0, 6.0, 7.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }),
    )
    .expect("3D-rooted asset accepts a root_transform override");
    let root = result.root_entities[0];
    let transform = world.get_component::<LocalTransform3D>(root).unwrap();
    assert_eq!(transform.position, Vec3::new(5.0, 6.0, 7.0));
}
