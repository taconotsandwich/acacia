// Phase gate integration test from the architecture doc (4a_node-system.md):
//
// "Create a node file programmatically: 10 entities, 3-deep hierarchy, mixed engine
//  and script components. Save to `.acacia`. Load back. Assert every entity,
//  field, and hierarchy relationship matches the original."
//
// This test is a black-box exercise of the public API. It does NOT peek at
// internals -- it only uses the crate's public types and functions.

use acacia_core::__private::collections::HashSet;

use acacia_api_desc::FieldType;
use acacia_ecs::hierarchy::{Children, Parent};
use acacia_ecs::layers::RenderLayers;
use acacia_ecs::transform3d::{GlobalTransform3D, LocalTransform3D};
use acacia_ecs::World;
use acacia_node::{
    load_node, register_render_layers_node_descriptor, save_node, three_way_merge, to_toml_string,
    MergeResult, NodeComponentRegistry, NodeData, NodeDimension, NodeFile, NodeHeader,
    NodeSettings, TransformData3D,
};
use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

// -- Test components (simulating "mixed engine and script components") ----------

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, acacia_ecs::Component)]
struct Health {
    hp: u32,
    max_hp: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, acacia_ecs::Component)]
struct Speed {
    value: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, acacia_ecs::Component)]
struct Damage {
    amount: f32,
    kind: u32,
}

// -- Helpers -------------------------------------------------------------------

fn setup_world() -> World {
    let mut world = World::new();
    world.register_component::<NodeDimension>("NodeDimension");
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    world.register_component::<RenderLayers>("RenderLayers");
    world.register_component::<Health>("Health");
    world.register_component::<Speed>("Speed");
    world.register_component::<Damage>("Damage");
    world
}

/// Spawn a 3D node entity: a fresh entity carrying the `NodeDimension::D3`
/// marker that the serializer now requires on every node.
fn spawn_3d(world: &mut World) -> acacia_core::Entity {
    let entity = world.spawn();
    world.assign_id(entity);
    world.add_component(entity, NodeDimension::D3);
    entity
}

fn setup_registry() -> NodeComponentRegistry {
    let mut r = NodeComponentRegistry::new();
    r.register_with_fields::<Health>(
        "Health",
        vec![
            acacia_api_desc::field_descriptor!("hp", "HP", FieldType::U32),
            acacia_api_desc::field_descriptor!("max_hp", "Max HP", FieldType::U32),
        ],
    );
    r.register_with_fields::<Speed>(
        "Speed",
        vec![acacia_api_desc::field_descriptor!(
            "value",
            "Value",
            FieldType::F32
        )],
    );
    r.register_with_fields::<Damage>(
        "Damage",
        vec![
            acacia_api_desc::field_descriptor!("amount", "Amount", FieldType::F32),
            acacia_api_desc::field_descriptor!("kind", "Kind", FieldType::U32),
        ],
    );
    register_render_layers_node_descriptor(&mut r);
    r
}

// -- The actual phase gate test ------------------------------------------------

#[test]
fn phase_gate_10_entity_full_round_trip() {
    let mut world = setup_world();
    let registry = setup_registry();

    // ---- Build node file: 10 entities, 3-deep hierarchy, mixed components ----
    //
    //  root_a (pos 1,0,0; Health + Speed)
    //    child_a1 (pos 0,1,0; Damage)
    //      grandchild_a1a (pos 0,0,1; Health)
    //      grandchild_a1b (pos 0,0,2; Speed + RenderLayers)
    //    child_a2 (pos 0,2,0; Health + Damage)
    //  root_b (pos 10,0,0; Speed)
    //    child_b1 (pos 0,3,0; RenderLayers)
    //    child_b2 (pos 0,4,0)
    //      grandchild_b2a (pos 0,0,5; Health + Speed + Damage)
    //  root_c (pos 20,0,0)

    let root_a = spawn_3d(&mut world);
    world.add_component(
        root_a,
        LocalTransform3D {
            position: Vec3::new(1.0, 0.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    world.add_component(
        root_a,
        Health {
            hp: 100,
            max_hp: 100,
        },
    );
    world.add_component(root_a, Speed { value: 5.0 });

    let child_a1 = spawn_3d(&mut world);
    world.add_component(
        child_a1,
        LocalTransform3D {
            position: Vec3::new(0.0, 1.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    world.add_component(
        child_a1,
        Damage {
            amount: 10.0,
            kind: 1,
        },
    );
    world.set_parent(child_a1, root_a);

    let grandchild_a1a = spawn_3d(&mut world);
    world.add_component(
        grandchild_a1a,
        LocalTransform3D {
            position: Vec3::new(0.0, 0.0, 1.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    world.add_component(grandchild_a1a, Health { hp: 50, max_hp: 50 });
    world.set_parent(grandchild_a1a, child_a1);

    let grandchild_a1b = spawn_3d(&mut world);
    world.add_component(
        grandchild_a1b,
        LocalTransform3D {
            position: Vec3::new(0.0, 0.0, 2.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    world.add_component(grandchild_a1b, Speed { value: 3.0 });
    world.add_component(grandchild_a1b, RenderLayers(0b101));
    world.set_parent(grandchild_a1b, child_a1);

    let child_a2 = spawn_3d(&mut world);
    world.add_component(
        child_a2,
        LocalTransform3D {
            position: Vec3::new(0.0, 2.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    world.add_component(
        child_a2,
        Health {
            hp: 80,
            max_hp: 100,
        },
    );
    world.add_component(
        child_a2,
        Damage {
            amount: 25.0,
            kind: 2,
        },
    );
    world.set_parent(child_a2, root_a);

    let root_b = spawn_3d(&mut world);
    world.add_component(
        root_b,
        LocalTransform3D {
            position: Vec3::new(10.0, 0.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    world.add_component(root_b, Speed { value: 8.0 });
    world.set_parent(root_b, root_a);

    let child_b1 = spawn_3d(&mut world);
    world.add_component(
        child_b1,
        LocalTransform3D {
            position: Vec3::new(0.0, 3.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    world.add_component(child_b1, RenderLayers(0b11));
    world.set_parent(child_b1, root_b);

    let child_b2 = spawn_3d(&mut world);
    world.add_component(
        child_b2,
        LocalTransform3D {
            position: Vec3::new(0.0, 4.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    world.set_parent(child_b2, root_b);

    let grandchild_b2a = spawn_3d(&mut world);
    world.add_component(
        grandchild_b2a,
        LocalTransform3D {
            position: Vec3::new(0.0, 0.0, 5.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    world.add_component(
        grandchild_b2a,
        Health {
            hp: 200,
            max_hp: 200,
        },
    );
    world.add_component(grandchild_b2a, Speed { value: 12.0 });
    world.add_component(
        grandchild_b2a,
        Damage {
            amount: 50.0,
            kind: 3,
        },
    );
    world.set_parent(grandchild_b2a, child_b2);

    let root_c = spawn_3d(&mut world);
    world.add_component(
        root_c,
        LocalTransform3D {
            position: Vec3::new(20.0, 0.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    world.set_parent(root_c, root_a);

    let all_entities = vec![
        root_a,
        child_a1,
        grandchild_a1a,
        grandchild_a1b,
        child_a2,
        root_b,
        child_b1,
        child_b2,
        grandchild_b2a,
        root_c,
    ];

    assert_eq!(all_entities.len(), 10);

    // Collect original UUIDs and data for later comparison.
    let original_uuids: Vec<Uuid> = all_entities
        .iter()
        .map(|&e| world.get_entity_id(e).unwrap())
        .collect();

    // ---- Save ----
    let node_file_id = Uuid::new_v4();
    let tree = save_node(
        &world,
        &registry,
        node_file_id,
        "Phase Gate Tree",
        &all_entities,
    )
    .expect("save_node should succeed");
    let toml_str = to_toml_string(&tree).expect("to_toml_string should succeed");

    // Sanity: the TOML should contain our node file name and all 10 node UUIDs.
    assert!(toml_str.contains("Phase Gate Tree"));
    for uuid in &original_uuids {
        assert!(
            toml_str.contains(&uuid.to_string()),
            "TOML should contain UUID {}",
            uuid
        );
    }

    // ---- Load into a completely fresh world ----
    let mut world2 = setup_world();
    let result = load_node(&mut world2, &registry, &toml_str).expect("load_node should succeed");

    assert_eq!(result.all_entities.len(), 10, "should load 10 entities");
    assert_eq!(result.node_name, "Phase Gate Tree");
    assert_eq!(result.node_id, node_file_id);

    // ---- Verify every entity, field, and hierarchy relationship ----

    // 1. All original UUIDs are present in the loaded world.
    let loaded_uuids: HashSet<Uuid> = result
        .all_entities
        .iter()
        .map(|&e| world2.get_entity_id(e).unwrap())
        .collect();
    for uuid in &original_uuids {
        assert!(
            loaded_uuids.contains(uuid),
            "loaded world missing UUID {}",
            uuid
        );
    }

    // 2. Check each entity's transform and components individually.
    for &orig_entity in &all_entities {
        let uuid = world.get_entity_id(orig_entity).unwrap();
        let loaded_entity = world2.lookup_by_id(uuid).unwrap();

        // Transform
        let orig_lt = world
            .get_component::<LocalTransform3D>(orig_entity)
            .unwrap();
        let loaded_lt = world2
            .get_component::<LocalTransform3D>(loaded_entity)
            .unwrap();
        assert_eq!(
            orig_lt.position, loaded_lt.position,
            "Position mismatch for UUID {}",
            uuid
        );
        assert_eq!(
            orig_lt.scale, loaded_lt.scale,
            "Scale mismatch for UUID {}",
            uuid
        );

        // Health (if present)
        match world.get_component::<Health>(orig_entity) {
            Some(orig) => {
                let loaded = world2
                    .get_component::<Health>(loaded_entity)
                    .unwrap_or_else(|| panic!("Missing Health on loaded UUID {}", uuid));
                assert_eq!(*orig, *loaded, "Health mismatch for UUID {}", uuid);
            }
            None => {
                assert!(
                    world2.get_component::<Health>(loaded_entity).is_none(),
                    "Unexpected Health on loaded UUID {}",
                    uuid
                );
            }
        }

        // Speed (if present)
        match world.get_component::<Speed>(orig_entity) {
            Some(orig) => {
                let loaded = world2
                    .get_component::<Speed>(loaded_entity)
                    .unwrap_or_else(|| panic!("Missing Speed on loaded UUID {}", uuid));
                assert_eq!(*orig, *loaded, "Speed mismatch for UUID {}", uuid);
            }
            None => {
                assert!(
                    world2.get_component::<Speed>(loaded_entity).is_none(),
                    "Unexpected Speed on loaded UUID {}",
                    uuid
                );
            }
        }

        // Damage (if present)
        match world.get_component::<Damage>(orig_entity) {
            Some(orig) => {
                let loaded = world2
                    .get_component::<Damage>(loaded_entity)
                    .unwrap_or_else(|| panic!("Missing Damage on loaded UUID {}", uuid));
                assert_eq!(*orig, *loaded, "Damage mismatch for UUID {}", uuid);
            }
            None => {
                assert!(
                    world2.get_component::<Damage>(loaded_entity).is_none(),
                    "Unexpected Damage on loaded UUID {}",
                    uuid
                );
            }
        }

        // RenderLayers (if present)
        match world.get_component::<RenderLayers>(orig_entity) {
            Some(orig) => {
                let loaded = world2
                    .get_component::<RenderLayers>(loaded_entity)
                    .unwrap_or_else(|| panic!("Missing RenderLayers on loaded UUID {}", uuid));
                assert_eq!(*orig, *loaded, "RenderLayers mismatch for UUID {}", uuid);
            }
            None => {
                assert!(
                    world2
                        .get_component::<RenderLayers>(loaded_entity)
                        .is_none(),
                    "Unexpected RenderLayers on loaded UUID {}",
                    uuid
                );
            }
        }
    }

    // 3. Hierarchy: check parent/child relationships.
    // root_a has children [child_a1, child_a2]
    let loaded_root_a = world2.lookup_by_id(original_uuids[0]).unwrap();
    let loaded_child_a1 = world2.lookup_by_id(original_uuids[1]).unwrap();
    let loaded_grandchild_a1a = world2.lookup_by_id(original_uuids[2]).unwrap();
    let loaded_grandchild_a1b = world2.lookup_by_id(original_uuids[3]).unwrap();
    let loaded_child_a2 = world2.lookup_by_id(original_uuids[4]).unwrap();
    let loaded_root_b = world2.lookup_by_id(original_uuids[5]).unwrap();
    let loaded_child_b1 = world2.lookup_by_id(original_uuids[6]).unwrap();
    let loaded_child_b2 = world2.lookup_by_id(original_uuids[7]).unwrap();
    let loaded_grandchild_b2a = world2.lookup_by_id(original_uuids[8]).unwrap();
    let loaded_root_c = world2.lookup_by_id(original_uuids[9]).unwrap();

    // root_a is the sole root.
    assert!(world2.get_component::<Parent>(loaded_root_a).is_none());
    // root_b and root_c are children of root_a.
    assert_eq!(
        world2.get_component::<Parent>(loaded_root_b).unwrap().0,
        loaded_root_a
    );
    assert_eq!(
        world2.get_component::<Parent>(loaded_root_c).unwrap().0,
        loaded_root_a
    );

    // child_a1's parent is root_a
    assert_eq!(
        world2.get_component::<Parent>(loaded_child_a1).unwrap().0,
        loaded_root_a
    );
    // child_a2's parent is root_a
    assert_eq!(
        world2.get_component::<Parent>(loaded_child_a2).unwrap().0,
        loaded_root_a
    );
    // grandchild_a1a's parent is child_a1
    assert_eq!(
        world2
            .get_component::<Parent>(loaded_grandchild_a1a)
            .unwrap()
            .0,
        loaded_child_a1
    );
    // grandchild_a1b's parent is child_a1
    assert_eq!(
        world2
            .get_component::<Parent>(loaded_grandchild_a1b)
            .unwrap()
            .0,
        loaded_child_a1
    );
    // child_b1's parent is root_b
    assert_eq!(
        world2.get_component::<Parent>(loaded_child_b1).unwrap().0,
        loaded_root_b
    );
    // child_b2's parent is root_b
    assert_eq!(
        world2.get_component::<Parent>(loaded_child_b2).unwrap().0,
        loaded_root_b
    );
    // grandchild_b2a's parent is child_b2
    assert_eq!(
        world2
            .get_component::<Parent>(loaded_grandchild_b2a)
            .unwrap()
            .0,
        loaded_child_b2
    );

    // 4. Round-trip identity: save(world2) == original TOML.
    let tree2 = save_node(
        &world2,
        &registry,
        node_file_id,
        "Phase Gate Tree",
        &result.all_entities,
    )
    .expect("second save should succeed");
    let toml2 = to_toml_string(&tree2).expect("second to_toml_string should succeed");
    assert_eq!(toml_str, toml2, "round-trip TOML should be identical");
}
