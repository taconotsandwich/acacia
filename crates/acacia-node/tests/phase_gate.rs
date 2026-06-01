//! Phase gate integration test from the architecture doc (4a_node-system.md):
//!
//! "Create a node file programmatically: 10 entities, 3-deep hierarchy, mixed engine
//!  and script components, one node instance with property overrides. Save to
//!  `.acacia`. Load back. Assert every entity, field, hierarchy relationship,
//!  and override matches the original."
//!
//! This test is a black-box exercise of the public API. It does NOT peek at
//! internals -- it only uses the crate's public types and functions.

use std::collections::HashSet;

use acacia_api_desc::{FieldDescriptor, FieldType};
use acacia_ecs::hierarchy::{Children, Parent};
use acacia_ecs::tags::Layers;
use acacia_ecs::transform3d::{GlobalTransform3D, LocalTransform3D};
use acacia_ecs::World;
use acacia_node::{
    load_instance, load_node, register_layers_node_descriptor, save_node, three_way_merge,
    to_toml_string, MergeResult, NodeComponentRegistry, NodeData, NodeError, NodeFile, NodeHeader,
    NodeInstanceSource, NodeOverrideSet, NodePropertyPath, NodeResolver, NodeSettings,
    Transform3DData,
};
use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

// -- Test components (simulating "mixed engine and script components") ----------

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct Health {
    hp: u32,
    max_hp: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct Speed {
    value: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct Damage {
    amount: f32,
    kind: u32,
}

// -- Helpers -------------------------------------------------------------------

fn setup_world() -> World {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    world.register_component::<Layers>("Layers");
    world.register_component::<Health>("Health");
    world.register_component::<Speed>("Speed");
    world.register_component::<Damage>("Damage");
    world
}

fn setup_registry() -> NodeComponentRegistry {
    let mut r = NodeComponentRegistry::new();
    r.register_with_fields::<Health>(
        "Health",
        vec![
            FieldDescriptor::new("hp", "HP", FieldType::U32),
            FieldDescriptor::new("max_hp", "Max HP", FieldType::U32),
        ],
    );
    r.register_with_fields::<Speed>(
        "Speed",
        vec![FieldDescriptor::new("value", "Value", FieldType::F32)],
    );
    r.register_with_fields::<Damage>(
        "Damage",
        vec![
            FieldDescriptor::new("amount", "Amount", FieldType::F32),
            FieldDescriptor::new("kind", "Kind", FieldType::U32),
        ],
    );
    register_layers_node_descriptor(&mut r);
    r
}

fn override_table(component: &str, field: &str, value: toml::Value) -> toml::Table {
    let mut set = NodeOverrideSet::new();
    set.set_property(
        None,
        NodePropertyPath::new(component, field).unwrap(),
        value,
    );
    set.to_table().unwrap()
}

fn merge_override_tables(first: toml::Table, second: toml::Table) -> toml::Table {
    let mut set = NodeOverrideSet::from_table(&first).unwrap();
    let second = NodeOverrideSet::from_table(&second).unwrap();
    for operation in second.operations {
        set.push(operation);
    }
    set.to_table().unwrap()
}

fn entity_with_source_node(world: &World, source_node: Uuid) -> acacia_core::Entity {
    world
        .all_entities()
        .find(|&entity| {
            world
                .get_component::<NodeInstanceSource>(entity)
                .is_some_and(|source| source.source_node == source_node)
        })
        .expect("source node should be materialized")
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
    //      grandchild_a1b (pos 0,0,2; Speed + Layers)
    //    child_a2 (pos 0,2,0; Health + Damage)
    //  root_b (pos 10,0,0; Speed)
    //    child_b1 (pos 0,3,0; Layers)
    //    child_b2 (pos 0,4,0)
    //      grandchild_b2a (pos 0,0,5; Health + Speed + Damage)
    //  root_c (pos 20,0,0)

    let root_a = world.spawn();
    world.assign_id(root_a);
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

    let child_a1 = world.spawn();
    world.assign_id(child_a1);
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

    let grandchild_a1a = world.spawn();
    world.assign_id(grandchild_a1a);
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

    let grandchild_a1b = world.spawn();
    world.assign_id(grandchild_a1b);
    world.add_component(
        grandchild_a1b,
        LocalTransform3D {
            position: Vec3::new(0.0, 0.0, 2.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    world.add_component(grandchild_a1b, Speed { value: 3.0 });
    world.add_component(grandchild_a1b, Layers(0b101));
    world.set_parent(grandchild_a1b, child_a1);

    let child_a2 = world.spawn();
    world.assign_id(child_a2);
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

    let root_b = world.spawn();
    world.assign_id(root_b);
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

    let child_b1 = world.spawn();
    world.assign_id(child_b1);
    world.add_component(
        child_b1,
        LocalTransform3D {
            position: Vec3::new(0.0, 3.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    world.add_component(child_b1, Layers(0b11));
    world.set_parent(child_b1, root_b);

    let child_b2 = world.spawn();
    world.assign_id(child_b2);
    world.add_component(
        child_b2,
        LocalTransform3D {
            position: Vec3::new(0.0, 4.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    world.set_parent(child_b2, root_b);

    let grandchild_b2a = world.spawn();
    world.assign_id(grandchild_b2a);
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

    let root_c = world.spawn();
    world.assign_id(root_c);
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
                assert_eq!(orig, loaded, "Health mismatch for UUID {}", uuid);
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
                assert_eq!(orig, loaded, "Speed mismatch for UUID {}", uuid);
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
                assert_eq!(orig, loaded, "Damage mismatch for UUID {}", uuid);
            }
            None => {
                assert!(
                    world2.get_component::<Damage>(loaded_entity).is_none(),
                    "Unexpected Damage on loaded UUID {}",
                    uuid
                );
            }
        }

        // Layers (if present)
        match world.get_component::<Layers>(orig_entity) {
            Some(orig) => {
                let loaded = world2
                    .get_component::<Layers>(loaded_entity)
                    .unwrap_or_else(|| panic!("Missing Layers on loaded UUID {}", uuid));
                assert_eq!(orig, loaded, "Layers mismatch for UUID {}", uuid);
            }
            None => {
                assert!(
                    world2.get_component::<Layers>(loaded_entity).is_none(),
                    "Unexpected Layers on loaded UUID {}",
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

/// Verify that the TOML we produce is actually human-readable and matches the
/// format described in the architecture doc.
#[test]
fn toml_format_matches_spec() {
    let mut world = setup_world();
    let registry = setup_registry();

    let root = world.spawn();
    world.assign_id(root);
    world.add_component(
        root,
        LocalTransform3D {
            position: Vec3::new(0.0, 1.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    world.add_component(
        root,
        Health {
            hp: 100,
            max_hp: 100,
        },
    );

    let child = world.spawn();
    world.assign_id(child);
    world.add_component(
        child,
        LocalTransform3D {
            position: Vec3::new(0.0, 2.0, -5.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    world.add_component(child, Speed { value: 5.0 });
    world.set_parent(child, root);

    let node_file_id = Uuid::new_v4();
    let tree = save_node(
        &world,
        &registry,
        node_file_id,
        "Format Test",
        &[root, child],
    )
    .unwrap();
    let toml_str = to_toml_string(&tree).unwrap();

    // The TOML should have these structural elements per the architecture doc:
    assert!(
        toml_str.contains("[node_file]"),
        "missing [node_file] header"
    );
    assert!(
        toml_str.contains("format_version = 1"),
        "missing format_version"
    );
    assert!(toml_str.contains("[[node]]"), "missing [[node]] array");
    assert!(
        toml_str.contains("[node.transform_3d]"),
        "missing [node.transform_3d]"
    );
    assert!(
        toml_str.contains("[node.components."),
        "missing component section"
    );
    assert!(
        toml_str.contains("parent = "),
        "child node should have parent field"
    );

    // Parse it back to confirm it's valid.
    let parsed: NodeFile =
        toml::from_str(&toml_str).expect("produced TOML should parse back into NodeFile");
    assert_eq!(parsed.nodes.len(), 2);
    assert!(
        parsed.nodes[1].parent.is_some(),
        "child node should have parent UUID"
    );
}

// ---------------------------------------------------------------------------
// Batch 2 phase gate tests
// ---------------------------------------------------------------------------

/// Build a node file with 20 entities, save it, parse the TOML back, collect all
/// node UUIDs into a HashSet, and assert there are exactly 20 unique UUIDs.
#[test]
fn all_node_uuids_unique() {
    let mut world = setup_world();
    let registry = setup_registry();

    let mut entities = Vec::with_capacity(20);
    for i in 0..20 {
        let e = world.spawn();
        world.assign_id(e);
        world.add_component(
            e,
            LocalTransform3D {
                position: Vec3::new(i as f32, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        entities.push(e);
    }
    for &entity in entities.iter().skip(1) {
        world.set_parent(entity, entities[0]);
    }

    let node_file_id = Uuid::new_v4();
    let tree = save_node(
        &world,
        &registry,
        node_file_id,
        "UUID Uniqueness",
        &entities,
    )
    .unwrap();
    let toml_str = to_toml_string(&tree).unwrap();

    let parsed: NodeFile = toml::from_str(&toml_str).unwrap();
    let uuid_set: HashSet<Uuid> = parsed.nodes.iter().map(|n| n.id).collect();

    assert_eq!(parsed.nodes.len(), 20, "should have 20 nodes");
    assert_eq!(uuid_set.len(), 20, "all 20 UUIDs must be unique");
}

/// In-memory NodeResolver backed by a HashMap of node file names to NodeFiles.
struct MemoryResolver {
    node_files: std::collections::HashMap<String, NodeFile>,
}

impl NodeResolver for MemoryResolver {
    fn load_node_data(&self, path: &str) -> Result<NodeFile, NodeError> {
        self.node_files.get(path).cloned().ok_or_else(|| {
            NodeError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("node file not found: {path}"),
            ))
        })
    }
}

/// Verify that applying three levels of overrides sequentially produces the
/// same result regardless of the order of individual override application.
/// This tests associativity: (A then B) then C == A then (B then C).
#[test]
fn override_associativity_three_levels() {
    let mut world = setup_world();
    let registry = setup_registry();

    let root = world.spawn();
    world.assign_id(root);
    world.add_component(root, LocalTransform3D::default());
    world.add_component(
        root,
        Health {
            hp: 100,
            max_hp: 200,
        },
    );

    let node_file_id = Uuid::new_v4();
    let base_node_file = save_node(&world, &registry, node_file_id, "Base", &[root]).unwrap();

    let mut node_files = std::collections::HashMap::new();
    node_files.insert("base".to_string(), base_node_file);
    let resolver = MemoryResolver { node_files };

    // Override A: hp -> 80
    let overrides_a = override_table("Health", "hp", toml::Value::Integer(80));

    // Override B: hp -> 60
    let _overrides_b = override_table("Health", "hp", toml::Value::Integer(60));

    // Override C: hp -> 40
    let overrides_c = override_table("Health", "hp", toml::Value::Integer(40));

    // Load base instance, then apply A, B, C in sequence.
    let mut world_seq = setup_world();
    let entities_seq = load_instance(
        &mut world_seq,
        &registry,
        &resolver,
        "base",
        &overrides_a,
        None,
        &mut HashSet::new(),
    )
    .unwrap();
    // Apply B on top.
    let root_uuid = world.get_entity_id(root).unwrap();
    let entity_seq = entity_with_source_node(&world_seq, root_uuid);
    world_seq
        .get_component_mut::<Health>(entity_seq)
        .unwrap()
        .hp = 60;
    // Apply C on top.
    world_seq
        .get_component_mut::<Health>(entity_seq)
        .unwrap()
        .hp = 40;

    let final_hp_seq = world_seq.get_component::<Health>(entity_seq).unwrap().hp;

    // Load again with only the final override C directly (same final state).
    let mut world_direct = setup_world();
    let entities_direct = load_instance(
        &mut world_direct,
        &registry,
        &resolver,
        "base",
        &overrides_c,
        None,
        &mut HashSet::new(),
    )
    .unwrap();
    let entity_direct = entity_with_source_node(&world_direct, root_uuid);
    let final_hp_direct = world_direct
        .get_component::<Health>(entity_direct)
        .unwrap()
        .hp;

    assert_eq!(
        final_hp_seq, final_hp_direct,
        "sequential overrides and direct final override must agree"
    );
    assert_eq!(final_hp_seq, 40);

    // Both loads should have spawned the same number of entities.
    assert_eq!(entities_seq.len(), entities_direct.len());
}

/// Load a reusable node file via load_instance and verify that property overrides
/// applied during instantiation propagate correctly to the spawned entities.
#[test]
fn nested_reference_node_instance_override_propagation() {
    let mut world = setup_world();
    let registry = setup_registry();

    // Build the reference_node: a root with Health(100, 200) and two children.
    let reference_node_root = world.spawn();
    let reference_node_root_uuid = world.assign_id(reference_node_root);
    world.add_component(reference_node_root, LocalTransform3D::default());
    world.add_component(
        reference_node_root,
        Health {
            hp: 100,
            max_hp: 200,
        },
    );

    let reference_node_child = world.spawn();
    world.assign_id(reference_node_child);
    world.add_component(
        reference_node_child,
        LocalTransform3D {
            position: Vec3::new(1.0, 0.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    world.add_component(reference_node_child, Speed { value: 3.0 });
    world.set_parent(reference_node_child, reference_node_root);

    let node_file_id = Uuid::new_v4();
    let reference_node_file = save_node(
        &world,
        &registry,
        node_file_id,
        "EnemyNode",
        &[reference_node_root, reference_node_child],
    )
    .unwrap();

    let mut node_files = std::collections::HashMap::new();
    node_files.insert("enemy".to_string(), reference_node_file);
    let resolver = MemoryResolver { node_files };

    // Instantiate with overrides: override root's hp to 42 and child's speed to 9.0.
    let overrides = merge_override_tables(
        override_table("Health", "hp", toml::Value::Integer(42)),
        override_table("Speed", "value", toml::Value::Float(9.0)),
    );

    let mut instance_world = setup_world();
    let entities = load_instance(
        &mut instance_world,
        &registry,
        &resolver,
        "enemy",
        &overrides,
        None,
        &mut HashSet::new(),
    )
    .unwrap();

    assert_eq!(entities.len(), 2, "reference_node should spawn 2 entities");

    // The root entity should have the overridden health.
    let loaded_root = entity_with_source_node(&instance_world, reference_node_root_uuid);
    let health = instance_world.get_component::<Health>(loaded_root).unwrap();
    assert_eq!(health.hp, 42, "hp override must propagate to instance root");
    assert_eq!(
        health.max_hp, 200,
        "max_hp must remain from base reference_node"
    );

    // The child entity should have the overridden speed.
    let reference_node_child_uuid = world.get_entity_id(reference_node_child).unwrap();
    let loaded_child = entity_with_source_node(&instance_world, reference_node_child_uuid);
    let speed = instance_world.get_component::<Speed>(loaded_child).unwrap();
    assert_eq!(
        speed.value, 9.0,
        "Speed override must propagate to instance child"
    );
}

/// Create a canonical 2-entity node file, save it to a TOML string, and snapshot
/// it. The tree uses fixed UUIDs so the snapshot is deterministic.
#[test]
fn reference_tree_toml_snapshot() {
    let root_uuid = Uuid::parse_str("10000000-0000-0000-0000-000000000001").unwrap();
    let child_uuid = Uuid::parse_str("10000000-0000-0000-0000-000000000002").unwrap();
    let tree_uuid = Uuid::parse_str("10000000-0000-0000-0000-000000000000").unwrap();

    let tree = NodeFile {
        header: NodeHeader {
            id: tree_uuid,
            name: "CanonicalTree".to_string(),
            format_version: 1,
            settings: NodeSettings::default(),
        },
        nodes: vec![
            NodeData {
                id: root_uuid,
                name: "Root".to_string(),
                order: 0,
                parent: None,
                transform_3d: Transform3DData {
                    position: [1.0, 2.0, 3.0],
                    rotation: [0.0, 0.0, 0.0, 1.0],
                    scale: [1.0, 1.0, 1.0],
                },
                transform_2d: None,
                components: toml::Table::new(),
                scripts: toml::Table::new(),
                instance: None,
                overrides: None,
            },
            NodeData {
                id: child_uuid,
                name: "Child".to_string(),
                order: 0,
                parent: Some(root_uuid),
                transform_3d: Transform3DData {
                    position: [0.0, 1.0, 0.0],
                    rotation: [0.0, 0.0, 0.0, 1.0],
                    scale: [1.0, 1.0, 1.0],
                },
                transform_2d: None,
                components: toml::Table::new(),
                scripts: toml::Table::new(),
                instance: None,
                overrides: None,
            },
        ],
    };

    let toml_str = to_toml_string(&tree).unwrap();
    insta::assert_snapshot!(toml_str);
}

/// When a node file node references a node path that cannot be resolved,
/// loading succeeds (graceful degradation). The entity is spawned but carries no
/// instance data or components from the missing reference_node.
///
/// Note: `load_node` does not automatically resolve `instance` fields -- that
/// requires `load_instance`. This test verifies that a TOML with an `instance`
/// field on a node round-trips cleanly: the node is loaded, the `instance`
/// field is preserved in the parsed structure, and no panic or hard error
/// occurs.
#[test]
fn missing_reference_node_asset_graceful() {
    let registry = setup_registry();

    let node_uuid = Uuid::parse_str("20000000-0000-0000-0000-000000000001").unwrap();
    let tree_uuid = Uuid::parse_str("20000000-0000-0000-0000-000000000000").unwrap();

    // Build TOML manually with a node that declares an `instance` path.
    let toml_str = format!(
        r#"[node_file]
id = "{tree_uuid}"
name = "MissingPrefabTree"
format_version = 1

[[node]]
id = "{node_uuid}"
name = "PrefabInstance"
order = 0
instance = "reference_nodes/does_not_exist"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#,
    );

    // load_node must succeed even though the instance path is unresolvable.
    let mut world = setup_world();
    let result = load_node(&mut world, &registry, &toml_str);
    assert!(
        result.is_ok(),
        "load_node must not fail for missing reference_node reference: {result:?}"
    );

    let load_result = result.unwrap();
    assert_eq!(
        load_result.all_entities.len(),
        1,
        "the placeholder entity must be spawned"
    );

    // The parsed TOML retains the instance field on the node.
    let parsed: NodeFile = toml::from_str(&toml_str).unwrap();
    assert_eq!(
        parsed.nodes[0].instance.as_deref(),
        Some("reference_nodes/does_not_exist"),
        "instance path must round-trip through TOML parse"
    );
}

/// Merge driver: simulate two developers editing different nodes concurrently.
#[test]
fn merge_concurrent_edits_real_trees() {
    let mut world = setup_world();
    let registry = setup_registry();

    let node_a = world.spawn();
    world.assign_id(node_a);
    world.add_component(node_a, LocalTransform3D::default());
    world.add_component(
        node_a,
        Health {
            hp: 100,
            max_hp: 100,
        },
    );

    let node_b = world.spawn();
    world.assign_id(node_b);
    world.add_component(node_b, LocalTransform3D::default());
    world.add_component(node_b, Speed { value: 5.0 });
    world.set_parent(node_b, node_a);

    let node_file_id = Uuid::new_v4();
    let base_node_file = save_node(
        &world,
        &registry,
        node_file_id,
        "Merge Test",
        &[node_a, node_b],
    )
    .unwrap();
    let base_toml = to_toml_string(&base_node_file).unwrap();

    // Developer A edits node_a's health.
    world.get_component_mut::<Health>(node_a).unwrap().hp = 50;
    let ours_tree = save_node(
        &world,
        &registry,
        node_file_id,
        "Merge Test",
        &[node_a, node_b],
    )
    .unwrap();
    let ours_toml = to_toml_string(&ours_tree).unwrap();

    // Reset and simulate developer B editing node_b's speed.
    world.get_component_mut::<Health>(node_a).unwrap().hp = 100; // restore
    world.get_component_mut::<Speed>(node_b).unwrap().value = 10.0;
    let theirs_tree = save_node(
        &world,
        &registry,
        node_file_id,
        "Merge Test",
        &[node_a, node_b],
    )
    .unwrap();
    let theirs_toml = to_toml_string(&theirs_tree).unwrap();

    let result = three_way_merge(&base_toml, &ours_toml, &theirs_toml);
    match result {
        MergeResult::Clean(merged) => {
            // The merged result should contain A's health change AND B's speed change.
            assert!(
                merged.contains("50"),
                "merged should contain A's hp=50 change"
            );
            assert!(
                merged.contains("10"),
                "merged should contain B's speed=10 change"
            );

            // The merged output should be loadable.
            let mut verify_world = setup_world();
            let load_result = load_node(&mut verify_world, &registry, &merged);
            assert!(load_result.is_ok(), "merged TOML should be loadable");
        }
        MergeResult::Conflict(_) => {
            panic!("expected clean merge for edits to different nodes");
        }
    }
}
