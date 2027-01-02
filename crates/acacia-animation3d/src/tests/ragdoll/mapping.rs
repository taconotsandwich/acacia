//! The authored ragdoll mapping: its saved node form, the body references its
//! rows hold, and the runtime control the engine adds beside it.

use acacia_app::{App, MinimalPlugins};
use acacia_binary::{Table, Value};
use acacia_core::AssetId;
use acacia_core::engine::EntityBits;
use acacia_ecs::World;
use acacia_node::node_component::equivalence::{descriptor_id_report, value_report};
use acacia_node::{NodeComponent, NodeComponentRegistry};

use super::*;
use crate::components::Animator3D;
use crate::engine::ragdoll::{check_transition, state};
use crate::node_descriptors::register_ragdoll_mapping_3d_descriptor;
use crate::runtime_plugin::AnimationRuntimePlugin;
use acacia_animation_core::{AnimationUpdateMode, ParameterLayout, RagdollTransitionError};

/// The `DescriptorId` and every `FieldId` of the mapping: a baked node file
/// and the editor address the component and its fields by them.
const DESCRIPTOR_PIN: &str = "\
key acacia.animation.RagdollMapping3D
id e3475bb6-0241-5ab0-b6f5-dac2db73dc9b
field 0 RecoveryRootBone
  id 371f4021-491d-5efa-96bf-7e96b2cbcfa0
field 1 Bones
  id c34a9cc7-18b3-54bf-910e-4b25e898ee42
";

const DEFAULT_VALUE_PIN: &str = "\
table
  Bones = array 0
  RecoveryRootBone = int 0
";

const CONTROLLER_ID: uuid::Uuid = uuid::Uuid::from_u128(0x5a1d_0000_0000_4000_8000_0000_0000_0001);
const PELVIS_ID: uuid::Uuid = uuid::Uuid::from_u128(0x5a1d_0000_0000_4000_8000_0000_0000_0002);
const SPINE_ID: uuid::Uuid = uuid::Uuid::from_u128(0x5a1d_0000_0000_4000_8000_0000_0000_0003);

fn registry() -> NodeComponentRegistry {
    let mut registry = NodeComponentRegistry::new();
    register_ragdoll_mapping_3d_descriptor(&mut registry);
    registry
}

fn world() -> World {
    let mut world = World::new();
    acacia_node::register_node_runtime_components(&mut world);
    world.register_component::<RagdollMapping3D>("RagdollMapping3D");
    world
}

fn row(bone: i64, body: &str, weight: f64) -> Value {
    let mut row = Table::new();
    row.insert("BoneIndex".to_string(), Value::Integer(bone));
    row.insert("Body".to_string(), Value::String(body.to_string()));
    row.insert("PhysicsWeight".to_string(), Value::Float(weight));
    Value::Table(row)
}

fn authored(root: i64, rows: Vec<Value>) -> Value {
    let mut table = Table::new();
    table.insert("RecoveryRootBone".to_string(), Value::Integer(root));
    table.insert("Bones".to_string(), Value::Array(rows));
    Value::Table(table)
}

fn load(world: &mut World, value: &Value) -> Result<Entity, acacia_node::NodeError> {
    let entity = world.spawn();
    let registry = registry();
    let registration = registry.get_by_name("RagdollMapping3D").unwrap();
    (registration.deserialize_fn)(world, entity, value)?;
    Ok(entity)
}

/// A controller whose mapping drives its two child bodies: the spine half
/// simulated, the pelvis fully and as the recovery root.
fn character_file() -> acacia_node::NodeFile {
    acacia_node::parse_node_file(&format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-00000000a001"
name = "Character"
format_version = {format}

[[node]]
id = "{CONTROLLER_ID}"
name = "Character"
dimension = "3d"

[node.components.RagdollMapping3D]
RecoveryRootBone = 1

[[node.components.RagdollMapping3D.Bones]]
BoneIndex = 1
Body = "{PELVIS_ID}"
PhysicsWeight = 1.0

[[node.components.RagdollMapping3D.Bones]]
BoneIndex = 2
Body = "{SPINE_ID}"
PhysicsWeight = 0.5

[[node]]
id = "{PELVIS_ID}"
name = "Pelvis"
dimension = "3d"
parent = "{CONTROLLER_ID}"

[[node]]
id = "{SPINE_ID}"
name = "Spine"
dimension = "3d"
parent = "{CONTROLLER_ID}"
"#,
        format = acacia_node::NODE_FILE_FORMAT,
    ))
    .unwrap()
}

#[test]
fn the_saved_form_keeps_its_ids_and_starts_empty() {
    assert_eq!(
        descriptor_id_report(&RagdollMapping3D::component_descriptor()),
        DESCRIPTOR_PIN
    );
    assert_eq!(
        value_report(&RagdollMapping3D::default_component_value()),
        DEFAULT_VALUE_PIN
    );
}

#[cfg(feature = "authoring")]
#[test]
fn ragdoll_bone_row_descriptor_defaults_physics_weight_to_one() {
    let descriptor = RagdollMapping3D::component_descriptor();
    let bones = descriptor
        .fields
        .iter()
        .find(|field| field.name == "Bones")
        .expect("Bones field");
    let acacia_api_desc::FieldType::Array { element } = &bones.ty else {
        panic!("expected Bones array field");
    };
    let acacia_api_desc::FieldType::Table { fields } = element.as_ref() else {
        panic!("expected Bones table element");
    };
    let weight = fields
        .iter()
        .find(|field| field.name == "PhysicsWeight")
        .expect("PhysicsWeight field");
    assert_eq!(
        weight.default_value.as_ref().and_then(|value| value.0.as_f64()),
        Some(1.0)
    );
}

#[test]
fn every_spawned_character_maps_its_own_bodies() {
    let mut world = world();
    let registry = registry();
    let file = character_file();
    for _ in 0..2 {
        let spawned =
            acacia_node::instantiate_node_file_with_sources(&mut world, &registry, &file, Default::default()).unwrap();
        let mapping = world
            .get_component::<RagdollMapping3D>(spawned.source_entities[&CONTROLLER_ID])
            .unwrap();
        assert_eq!(mapping.recovery_root_bone(), 1);
        assert_eq!(
            mapping.bones(),
            [
                RagdollBoneBinding {
                    bone_index: 1,
                    body: spawned.source_entities[&PELVIS_ID],
                    physics_weight: 1.0,
                },
                RagdollBoneBinding {
                    bone_index: 2,
                    body: spawned.source_entities[&SPINE_ID],
                    physics_weight: 0.5,
                },
            ]
        );
        assert!(!mapping.has_body_offsets());
    }
}

#[test]
fn saving_writes_each_rows_body_id_and_loads_back_to_the_same_rows() {
    let mut world = world();
    let body = world.spawn();
    let body_id = world.assign_id(body);
    let holder = world.spawn();
    world.add_component(
        holder,
        RagdollMapping3D::default().with_recovery_root_bone(3).with_bones(vec![
            RagdollBoneBinding {
                bone_index: 3,
                body,
                physics_weight: 0.25,
            },
            RagdollBoneBinding {
                bone_index: 4,
                body: Entity::PLACEHOLDER,
                physics_weight: 1.0,
            },
        ]),
    );
    let registry = registry();
    let registration = registry.get_by_name("RagdollMapping3D").unwrap();

    let saved = (registration.serialize_fn.as_ref().unwrap())(&world, holder)
        .unwrap()
        .unwrap();

    let body_id = body_id.hyphenated().to_string();
    assert_eq!(saved, authored(3, vec![row(3, &body_id, 0.25), row(4, "", 1.0)]));
    let loaded = load(&mut world, &saved).unwrap();
    let mapping = world.get_component::<RagdollMapping3D>(loaded).unwrap();
    assert_eq!(mapping.recovery_root_bone(), 3);
    assert_eq!(
        mapping.bones(),
        world.get_component::<RagdollMapping3D>(holder).unwrap().bones()
    );
}

#[test]
fn a_row_without_a_weight_takes_the_whole_simulated_pose() {
    let mut world = world();
    let mut bare = Table::new();
    bare.insert("BoneIndex".to_string(), Value::Integer(2));

    let entity = load(&mut world, &authored(2, vec![Value::Table(bare)])).unwrap();

    assert_eq!(
        world.get_component::<RagdollMapping3D>(entity).unwrap().bones(),
        [RagdollBoneBinding {
            bone_index: 2,
            body: Entity::PLACEHOLDER,
            physics_weight: 1.0,
        }]
    );
}

#[test]
fn malformed_rows_fail_the_component_and_name_the_row() {
    let mut world = world();
    let mut not_rows = Table::new();
    not_rows.insert("Bones".to_string(), Value::Integer(1));
    let mut bad_bone = Table::new();
    bad_bone.insert("BoneIndex".to_string(), Value::Integer(70_000));
    let mut bad_weight = Table::new();
    bad_weight.insert("PhysicsWeight".to_string(), Value::String("full".to_string()));

    for (value, message) in [
        (Value::Table(not_rows), "field 'Bones' must be an array of tables"),
        (authored(0, vec![Value::Integer(1)]), "field 'Bones[0]' must be a table"),
        (
            authored(0, vec![row(0, "", 1.0), Value::Table(bad_bone)]),
            "field 'Bones[1].BoneIndex' must be between 0 and 65535",
        ),
        (
            authored(0, vec![Value::Table(bad_weight)]),
            "field 'Bones[0].PhysicsWeight' must be a float",
        ),
    ] {
        let error = load(&mut world, &value).unwrap_err();
        assert_eq!(
            error.to_string(),
            format!("component deserialization error: RagdollMapping3D: {message}")
        );
    }
}

#[test]
fn the_engine_adds_and_keeps_the_control_of_every_mapping() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(AnimationRuntimePlugin);
    let entity = app.world.spawn();

    app.world.insert(entity, RagdollMapping3D::default());

    assert_eq!(
        app.world.get::<RagdollControl>(entity).as_deref(),
        Some(&RagdollControl::default())
    );
    assert!(!app.world.remove_component::<RagdollControl>(entity));
    assert!(app.world.get::<RagdollControl>(entity).is_some());
}

#[test]
fn a_control_left_after_its_mapping_is_removed_starts_and_reads_no_ragdoll() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(AnimationRuntimePlugin);
    let entity = app.world.spawn();
    let mut animator = crate::engine::animator_new(AssetId::NIL, 0, &ParameterLayout::default());
    animator.set_update_mode(AnimationUpdateMode::Fixed);
    app.world.insert(entity, animator);
    app.world.insert(entity, RagdollMapping3D::default());

    assert!(app.world.remove_component::<RagdollMapping3D>(entity));

    let animator = app.world.get::<Animator3D>(entity);
    let mapping = app.world.get::<RagdollMapping3D>(entity);
    let control = app.world.get::<RagdollControl>(entity);
    assert!(control.is_some());
    assert_eq!(
        check_transition(animator.as_deref(), mapping.as_deref(), 0.5),
        Err(RagdollTransitionError::MissingMapping)
    );
    assert_eq!(state(mapping.as_deref(), control.as_deref()), None);
}
