//! Phase-gate integration tests for the node loader's 2D transform handling.
//!
//! Covers these failure modes:
//! - Conflicting transforms on the same node -> parse error
//! - 2D child under 3D parent -> `InvalidDimensionEdge`
//! - 3D child under 2D parent -> `InvalidDimensionEdge`
//! - Pure 2D parent + 2D child -> loads cleanly, both spawned with LocalTransform2D

use acacia_node::NODE_FILE_FORMAT as NODE_FORMAT;

use acacia_ecs::World;
use acacia_ecs::transform2d::{GlobalTransform2D, LocalTransform2D};
use acacia_ecs::transform3d::LocalTransform3D;
use acacia_node::plugin::register_node_runtime_components;
use acacia_node::{NodeComponentRegistry, NodeError, load_node};

fn registry() -> NodeComponentRegistry {
    NodeComponentRegistry::new()
}

fn fresh_world() -> World {
    let mut world = World::new();
    register_node_runtime_components(&mut world);
    world
}

#[test]
fn conflicting_transforms_on_same_node_rejected() {
    let toml = &*format!(
        r#"
[node_file]
id = "11111111-0000-0000-0000-000000000001"
name = "Conflict"
format_version = {NODE_FORMAT}

[[node]]
id = "22222222-0000-0000-0000-000000000001"
name = "Bad"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]
"#
    );
    let mut world = fresh_world();
    let registry = registry();
    let result = load_node(&mut world, &registry, toml);
    assert!(
        matches!(result, Err(NodeError::ConflictingTransforms(_))),
        "expected ConflictingTransforms, got {:?}",
        result
    );
}

#[test]
fn mixed_dim_3d_parent_2d_child_rejected() {
    let toml = &*format!(
        r#"
[node_file]
id = "11111111-0000-0000-0000-000000000010"
name = "MixedDim3DTo2D"
format_version = {NODE_FORMAT}

[[node]]
id = "aaaaaaaa-0000-0000-0000-000000000001"
name = "ParentIs3D"
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[[node]]
id = "bbbbbbbb-0000-0000-0000-000000000002"
name = "ChildIs2D"
parent = "aaaaaaaa-0000-0000-0000-000000000001"
dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]
"#
    );
    let mut world = fresh_world();
    let registry = registry();
    let result = load_node(&mut world, &registry, toml);
    assert!(
        matches!(result, Err(NodeError::InvalidDimensionEdge { .. })),
        "expected InvalidDimensionEdge, got {:?}",
        result
    );
}

#[test]
fn mixed_dim_2d_parent_3d_child_rejected() {
    let toml = &*format!(
        r#"
[node_file]
id = "11111111-0000-0000-0000-000000000020"
name = "MixedDim2D3D"
format_version = {NODE_FORMAT}

[[node]]
id = "cccccccc-0000-0000-0000-000000000001"
name = "ParentIs2D"
dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]

[[node]]
id = "dddddddd-0000-0000-0000-000000000002"
name = "ChildIs3D"
parent = "cccccccc-0000-0000-0000-000000000001"
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#
    );
    let mut world = fresh_world();
    let registry = registry();
    let result = load_node(&mut world, &registry, toml);
    assert!(
        matches!(result, Err(NodeError::InvalidDimensionEdge { .. })),
        "expected InvalidDimensionEdge, got {:?}",
        result
    );
}

#[test]
fn pure_2d_hierarchy_loads_cleanly() {
    let toml = &*format!(
        r#"
[node_file]
id = "11111111-0000-0000-0000-000000000030"
name = "Pure2D"
format_version = {NODE_FORMAT}

[[node]]
id = "eeeeeeee-0000-0000-0000-000000000001"
name = "Parent"
dimension = "2d"

[node.transform_2d]
position = [10.0, 20.0]
rotation = 0.0
scale = [1.0, 1.0]

[[node]]
id = "ffffffff-0000-0000-0000-000000000002"
name = "Child"
parent = "eeeeeeee-0000-0000-0000-000000000001"
dimension = "2d"

[node.transform_2d]
position = [5.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]
"#
    );
    let mut world = fresh_world();
    let registry = registry();
    let result = load_node(&mut world, &registry, toml).expect("pure 2D file should load");
    assert_eq!(result.all_entities.len(), 2);
    assert_eq!(result.root_entities.len(), 1);

    // Every entity should have LocalTransform2D and none should have LocalTransform3D.
    for entity in &result.all_entities {
        assert!(
            world.get_component::<LocalTransform2D>(*entity).is_some(),
            "2D entity missing LocalTransform2D"
        );
        assert!(
            world.get_component::<LocalTransform3D>(*entity).is_none(),
            "2D entity should not have 3D LocalTransform3D"
        );
    }

    // Propagation runs as part of load. The child's global position should
    // equal parent position + child local position (both rotation=0,
    // scale=1).
    let child_entity = world
        .lookup_by_id(uuid::Uuid::parse_str("ffffffff-0000-0000-0000-000000000002").unwrap())
        .expect("child looked up by UUID");
    let child_global = world
        .get_component::<GlobalTransform2D>(child_entity)
        .map(|transform| *transform)
        .expect("child has GlobalTransform2D after propagation");
    assert!((child_global.position.x - 15.0).abs() < 1e-4);
    assert!((child_global.position.y - 20.0).abs() < 1e-4);
}

#[test]
fn pure_3d_hierarchy_still_works_after_2d_changes() {
    // Regression test: making transform_2d optional must not break existing
    // 3D-only files.
    let toml = &*format!(
        r#"
[node_file]
id = "11111111-0000-0000-0000-000000000040"
name = "Pure3D"
format_version = {NODE_FORMAT}

[[node]]
id = "11112222-0000-0000-0000-000000000001"
name = "Solo3D"
dimension = "3d"

[node.transform_3d]
position = [1.0, 2.0, 3.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#
    );
    let mut world = fresh_world();
    let registry = registry();
    let result = load_node(&mut world, &registry, toml).expect("pure 3D file should load");
    assert_eq!(result.all_entities.len(), 1);
    let entity = result.all_entities[0];
    let lt = world
        .get_component::<LocalTransform3D>(entity)
        .expect("3D entity has LocalTransform3D");
    assert_eq!(lt.position.x, 1.0);
    assert_eq!(lt.position.y, 2.0);
    assert_eq!(lt.position.z, 3.0);
}
