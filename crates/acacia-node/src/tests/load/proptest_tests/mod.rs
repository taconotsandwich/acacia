use super::*;
use crate::registry::NodeComponentRegistry;
use crate::save::{save_node, to_toml_string};
use acacia_api_desc::FieldType;
use acacia_ecs::hierarchy::{Children, Parent};
#[cfg(feature = "dimension-3d")]
use acacia_ecs::transform3d::{GlobalTransform3D, LocalTransform3D};
use acacia_ecs::World;
use glam::{Quat, Vec3};
use proptest::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct TestSpeed {
    value: f32,
}

fn setup_world() -> World {
    let mut world = World::new();
    #[cfg(feature = "dimension-3d")]
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    #[cfg(feature = "dimension-3d")]
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    world.register_component::<TestSpeed>("TestSpeed");
    world
}

fn setup_registry() -> NodeComponentRegistry {
    let mut registry = NodeComponentRegistry::new();
    registry.register_with_fields::<TestSpeed>(
        "TestSpeed",
        vec![acacia_api_desc::field_descriptor!(
            "value",
            "Value",
            FieldType::F32
        )],
    );
    registry
}

#[cfg(feature = "dimension-3d")]
fn build_random_tree(
    entity_count: usize,
    max_depth: usize,
    speeds: &[f32],
    positions: &[(f32, f32, f32)],
) -> (World, NodeComponentRegistry, Vec<Entity>) {
    let mut world = setup_world();
    let registry = setup_registry();

    world.register_component::<NodeDimension>("NodeDimension");
    let mut entities = Vec::with_capacity(entity_count);
    for i in 0..entity_count {
        let e = world.spawn();
        world.assign_id(e);

        // Save reads the authoritative dimension marker; these are 3D nodes.
        world.add_component(e, NodeDimension::D3);
        let pos = positions.get(i).copied().unwrap_or((0.0, 0.0, 0.0));
        world.add_component(
            e,
            LocalTransform3D {
                position: Vec3::new(pos.0, pos.1, pos.2),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );

        if let Some(&speed) = speeds.get(i) {
            if speed > 0.0 {
                world.add_component(e, TestSpeed { value: speed });
            }
        }

        entities.push(e);
    }

    // Build hierarchy: each non-root entity picks a parent from earlier entities.
    // Limit depth by tracking each entity's depth.
    let mut depths = vec![0usize; entity_count];
    for i in 1..entity_count {
        // Find a valid parent: any entity before us with depth < max_depth.
        let parent_idx = i % i.max(1);
        if depths[parent_idx] < max_depth {
            world.set_parent(entities[i], entities[parent_idx]);
            depths[i] = depths[parent_idx] + 1;
        }
    }

    (world, registry, entities)
}

#[cfg(feature = "dimension-3d")]
proptest! {
    #[test]
    fn random_node_round_trip(
        entity_count in 1usize..20,
        max_depth in 1usize..5,
        speeds in proptest::collection::vec(0.0f32..100.0, 1..20),
        positions in proptest::collection::vec(
            (-100.0f32..100.0, -100.0f32..100.0, -100.0f32..100.0),
            1..20,
        ),
    ) {
        let (world, registry, entities) = build_random_tree(
            entity_count,
            max_depth,
            &speeds,
            &positions,
        );

        let node_file_id = Uuid::new_v4();
        let tree = save_node(&world, &registry, node_file_id, "PropTest", &entities).unwrap();
        let toml_str = to_toml_string(&tree).unwrap();

        let mut world2 = setup_world();
        let result = load_node(&mut world2, &registry, &toml_str).unwrap();

        let tree2 = save_node(&world2, &registry, node_file_id, "PropTest", &result.all_entities).unwrap();
        let toml2 = to_toml_string(&tree2).unwrap();

        prop_assert_eq!(toml_str, toml2, "round-trip identity failed");
    }
}
