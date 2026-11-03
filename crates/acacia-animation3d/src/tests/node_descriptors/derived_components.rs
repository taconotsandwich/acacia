use super::super::*;

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_node::{NodeComponent, NodeComponentDescriptor};

use crate::graph::parameter::ParameterLayout;
use crate::lod_mode::AnimationLodMode;
use crate::montage::{BlendCurve, BlendParams, Montage};
use crate::root_motion::RootMotionMode;

const ANIMATOR_KEYS: [&str; 5] = ["Graph", "Speed", "LodMode", "LodLevel", "UpdateMode"];
const POSE_OUTPUT_KEYS: [&str; 1] = ["BoneCount"];
const SKINNING_DATA_KEYS: [&str; 1] = ["BoneCount"];
const MORPH_WEIGHTS_KEYS: [&str; 1] = ["Weights"];
const MORPH_ENTRY_KEYS: [&str; 2] = ["Name", "Weight"];

fn migrated_registry() -> NodeComponentRegistry {
    let mut registry = NodeComponentRegistry::new();
    register_animator3d_descriptor(&mut registry);
    register_pose_output_descriptor(&mut registry);
    register_skinning_data_descriptor(&mut registry);
    register_morph_weights_descriptor(&mut registry);
    registry
}

fn assert_exact_keys(table: &Table, expected: &[&str]) {
    assert_eq!(table.len(), expected.len());
    for key in expected {
        assert!(table.contains_key(*key), "missing key {key}");
    }
}

fn encoded_table(descriptor: &NodeComponentDescriptor, world: &World, entity: Entity) -> Table {
    let value = (descriptor.serialize_fn.as_ref().unwrap())(world, entity)
        .unwrap()
        .unwrap();
    value.as_table().unwrap().clone()
}

fn assert_fresh_animator(animator: &Animator3D, graph: AssetId, speed: f32, lod_level: u8) {
    assert_eq!(animator.graph_instance.graph_id(), graph);
    assert_eq!(animator.graph_instance.graph.id(), graph);
    assert!(animator.graph_instance.state.is_empty());
    assert!(animator.graph_instance.runtime.inertializers.is_empty());
    assert!(
        animator
            .graph_instance
            .runtime
            .motion_match_inertializers
            .is_empty()
    );
    assert!(
        animator
            .graph_instance
            .runtime
            .state_machine_transition_poses
            .is_empty()
    );
    assert!(
        animator
            .graph_instance
            .runtime
            .state_machine_transition_deltas
            .is_empty()
    );
    assert!(
        animator
            .graph_instance
            .runtime
            .previous_previous_output_pose
            .is_none()
    );
    assert!(
        animator
            .graph_instance
            .runtime
            .previous_output_pose
            .is_none()
    );
    assert!(
        animator
            .graph_instance
            .runtime
            .previous_entity_global
            .is_none()
    );
    assert!(animator.parameters.floats.is_empty());
    assert!(animator.parameters.bools.is_empty());
    assert!(animator.parameters.ints.is_empty());
    assert!(animator.parameters.triggers.is_empty());
    assert!(animator.parameters.vec3s.is_empty());
    assert_eq!(animator.parameter_layout, ParameterLayout::default());
    assert_eq!(animator.root_motion_mode, RootMotionMode::default());
    assert_eq!(animator.speed, speed);
    assert_eq!(animator.lod_level, lod_level);
    assert!(animator.montage_instances().is_empty());
    assert!(!animator.is_tag_active("unused"));
}

fn empty_montage() -> Montage {
    let blend = BlendParams {
        duration: 0.0,
        curve: BlendCurve::Linear,
    };
    Montage {
        slot: "Test".to_string(),
        sections: Vec::new(),
        duration: 0.0,
        blend_in: blend,
        blend_out: blend,
        blend_out_trigger: 0.0,
        root_motion: false,
        tags: Vec::new(),
    }
}

fn bone_count_value(count: i64) -> Value {
    let mut table = Table::new();
    table.insert("BoneCount".to_string(), Value::Integer(count));
    Value::Table(table)
}

fn default_animator_value() -> Value {
    let mut table = Table::new();
    table.insert("Graph".to_string(), Value::String(AssetId::NIL.to_string()));
    table.insert("Speed".to_string(), Value::Float(1.0));
    table.insert("LodMode".to_string(), Value::String("View".to_string()));
    table.insert("LodLevel".to_string(), Value::Integer(0));
    table.insert("UpdateMode".to_string(), Value::String("Frame".to_string()));
    Value::Table(table)
}

fn default_morph_weights_value() -> Value {
    let mut table = Table::new();
    table.insert("Weights".to_string(), Value::Array(Vec::new()));
    Value::Table(table)
}

fn morph_entry(name: &str, weight: f64) -> Value {
    let mut entry = Table::new();
    entry.insert("Name".to_string(), Value::String(name.to_string()));
    entry.insert("Weight".to_string(), Value::Float(weight));
    Value::Table(entry)
}

fn assert_morph_weights_error(weights: Value, expected_message: &str) {
    let mut table = Table::new();
    table.insert("Weights".to_string(), weights);
    let error = MorphWeights::decode_component(&Value::Table(table)).unwrap_err();
    match error {
        NodeError::ComponentDeserialize { component, message } => {
            assert_eq!(component, "MorphWeights");
            assert_eq!(message, expected_message);
        }
        error => panic!("expected ComponentDeserialize, got {error}"),
    }
}

#[test]
fn animator3d_round_trips_the_complete_on_disk_table() {
    let mut world = World::new();
    world.register_component::<Animator3D>("Animator3D");
    let registry = migrated_registry();
    let descriptor = registry.get_by_name("Animator3D").unwrap();
    let graph = AssetId::new();
    let mut authored = Table::new();
    authored.insert("Graph".to_string(), Value::String(graph.to_string()));
    authored.insert("Speed".to_string(), Value::Float(0.5));
    authored.insert("LodMode".to_string(), Value::String("Manual".to_string()));
    authored.insert("LodLevel".to_string(), Value::Integer(2));
    authored.insert("UpdateMode".to_string(), Value::String("Fixed".to_string()));
    assert_exact_keys(&authored, &ANIMATOR_KEYS);

    let entity = world.spawn();
    (descriptor.deserialize_fn)(&mut world, entity, &Value::Table(authored.clone())).unwrap();

    assert_fresh_animator(
        &world.get_component::<Animator3D>(entity).unwrap(),
        graph,
        0.5,
        2,
    );
    assert_eq!(
        world.get_component::<Animator3D>(entity).unwrap().lod_mode,
        AnimationLodMode::Manual
    );
    let handle = world
        .get_component_mut::<Animator3D>(entity)
        .unwrap()
        .play_montage(
            &empty_montage(),
            AssetId::NIL,
            crate::montage::MontagePlayOptions::new(crate::montage::SlotReplacement::BlendOut),
        );
    assert_eq!(handle.id(), 1);

    let encoded = encoded_table(descriptor, &world, entity);
    assert_exact_keys(&encoded, &ANIMATOR_KEYS);
    assert_eq!(encoded, authored);
}

#[test]
fn pose_output_round_trips_the_complete_on_disk_table() {
    let mut world = World::new();
    world.register_component::<PoseOutput>("PoseOutput");
    let registry = migrated_registry();
    let descriptor = registry.get_by_name("PoseOutput").unwrap();
    let authored = bone_count_value(3).as_table().unwrap().clone();
    assert_exact_keys(&authored, &POSE_OUTPUT_KEYS);

    let entity = world.spawn();
    (descriptor.deserialize_fn)(&mut world, entity, &Value::Table(authored.clone())).unwrap();

    let pose = world.get_component::<PoseOutput>(entity).unwrap();
    assert_eq!(pose.local_transforms.len(), 3);
    assert!(
        pose.local_transforms
            .iter()
            .all(|transform| *transform == BoneTransform::IDENTITY)
    );

    let encoded = encoded_table(descriptor, &world, entity);
    assert_exact_keys(&encoded, &POSE_OUTPUT_KEYS);
    assert_eq!(encoded, authored);
}

#[test]
fn skinning_data_round_trips_the_complete_on_disk_table() {
    let mut world = World::new();
    world.register_component::<SkinningData>("SkinningData");
    let registry = migrated_registry();
    let descriptor = registry.get_by_name("SkinningData").unwrap();
    let authored = bone_count_value(3).as_table().unwrap().clone();
    assert_exact_keys(&authored, &SKINNING_DATA_KEYS);

    let entity = world.spawn();
    (descriptor.deserialize_fn)(&mut world, entity, &Value::Table(authored.clone())).unwrap();

    let skinning = world.get_component::<SkinningData>(entity).unwrap();
    assert_eq!(skinning.matrices.len(), 3);
    assert!(
        skinning
            .matrices
            .iter()
            .all(|matrix| *matrix == glam::Mat4::IDENTITY)
    );

    let encoded = encoded_table(descriptor, &world, entity);
    assert_exact_keys(&encoded, &SKINNING_DATA_KEYS);
    assert_eq!(encoded, authored);
}

#[test]
fn morph_weights_declares_array_of_name_weight_tables() {
    let descriptor = MorphWeights::component_descriptor();
    assert_eq!(descriptor.fields.len(), 1);
    let weights = &descriptor.fields[0];
    assert_eq!(weights.name, "Weights");
    let desc::FieldType::Array { element } = &weights.ty else {
        panic!("MorphWeights.Weights must be an array");
    };
    let desc::FieldType::Table { fields } = element.as_ref() else {
        panic!("MorphWeights.Weights elements must be tables");
    };
    assert_eq!(fields.len(), 2);
    assert_eq!(fields[0].name, "Name");
    assert_eq!(fields[0].ty, desc::FieldType::String);
    assert_eq!(fields[1].name, "Weight");
    assert_eq!(fields[1].ty, desc::FieldType::F32);
}

#[test]
fn morph_weights_round_trip_empty_and_populated_arrays() {
    let mut world = World::new();
    world.register_component::<MorphWeights>("MorphWeights");
    let registry = migrated_registry();
    let descriptor = registry.get_by_name("MorphWeights").unwrap();
    let cases = [
        (Vec::new(), Vec::new()),
        (
            vec![morph_entry("Blink", 0.25), morph_entry("Smile", 0.75)],
            vec![("Blink".to_string(), 0.25), ("Smile".to_string(), 0.75)],
        ),
    ];

    for (entries, expected_weights) in cases {
        for entry in &entries {
            assert_exact_keys(entry.as_table().unwrap(), &MORPH_ENTRY_KEYS);
        }
        let mut authored = Table::new();
        authored.insert("Weights".to_string(), Value::Array(entries));
        assert_exact_keys(&authored, &MORPH_WEIGHTS_KEYS);

        let entity = world.spawn();
        (descriptor.deserialize_fn)(&mut world, entity, &Value::Table(authored.clone())).unwrap();
        assert_eq!(
            world.get_component::<MorphWeights>(entity).unwrap().weights,
            expected_weights
        );

        let encoded = encoded_table(descriptor, &world, entity);
        assert_exact_keys(&encoded, &MORPH_WEIGHTS_KEYS);
        for entry in encoded["Weights"].as_array().unwrap() {
            assert_exact_keys(entry.as_table().unwrap(), &MORPH_ENTRY_KEYS);
        }
        assert_eq!(encoded, authored);
    }
}

#[test]
fn migrated_components_decode_and_reencode_the_spec_defaults() {
    let mut world = World::new();
    world.register_component::<Animator3D>("Animator3D");
    world.register_component::<PoseOutput>("PoseOutput");
    world.register_component::<SkinningData>("SkinningData");
    world.register_component::<MorphWeights>("MorphWeights");
    let registry = migrated_registry();
    let empty = Value::Table(Table::new());

    let animator_entity = world.spawn();
    let animator_descriptor = registry.get_by_name("Animator3D").unwrap();
    (animator_descriptor.deserialize_fn)(&mut world, animator_entity, &empty).unwrap();
    assert_fresh_animator(
        &world.get_component::<Animator3D>(animator_entity).unwrap(),
        AssetId::NIL,
        1.0,
        0,
    );
    let animator_default = default_animator_value();
    assert_exact_keys(animator_default.as_table().unwrap(), &ANIMATOR_KEYS);
    assert_eq!(Animator3D::default_component_value(), animator_default);
    assert_eq!(
        encoded_table(animator_descriptor, &world, animator_entity),
        animator_default.as_table().unwrap().clone()
    );

    let pose_entity = world.spawn();
    let pose_descriptor = registry.get_by_name("PoseOutput").unwrap();
    (pose_descriptor.deserialize_fn)(&mut world, pose_entity, &empty).unwrap();
    assert!(
        world
            .get_component::<PoseOutput>(pose_entity)
            .unwrap()
            .local_transforms
            .is_empty()
    );
    let bone_count_default = bone_count_value(0);
    assert_exact_keys(bone_count_default.as_table().unwrap(), &POSE_OUTPUT_KEYS);
    assert_eq!(PoseOutput::default_component_value(), bone_count_default);
    assert_eq!(
        encoded_table(pose_descriptor, &world, pose_entity),
        bone_count_default.as_table().unwrap().clone()
    );

    let skinning_entity = world.spawn();
    let skinning_descriptor = registry.get_by_name("SkinningData").unwrap();
    (skinning_descriptor.deserialize_fn)(&mut world, skinning_entity, &empty).unwrap();
    assert!(
        world
            .get_component::<SkinningData>(skinning_entity)
            .unwrap()
            .matrices
            .is_empty()
    );
    assert_exact_keys(bone_count_default.as_table().unwrap(), &SKINNING_DATA_KEYS);
    assert_eq!(SkinningData::default_component_value(), bone_count_default);
    assert_eq!(
        encoded_table(skinning_descriptor, &world, skinning_entity),
        bone_count_default.as_table().unwrap().clone()
    );

    let morph_entity = world.spawn();
    let morph_descriptor = registry.get_by_name("MorphWeights").unwrap();
    (morph_descriptor.deserialize_fn)(&mut world, morph_entity, &empty).unwrap();
    assert!(
        world
            .get_component::<MorphWeights>(morph_entity)
            .unwrap()
            .weights
            .is_empty()
    );
    let morph_default = default_morph_weights_value();
    assert_exact_keys(morph_default.as_table().unwrap(), &MORPH_WEIGHTS_KEYS);
    assert_eq!(MorphWeights::default_component_value(), morph_default);
    assert_eq!(
        encoded_table(morph_descriptor, &world, morph_entity),
        morph_default.as_table().unwrap().clone()
    );
}

#[test]
fn animator3d_keeps_numeric_and_range_input_edges() {
    let mut world = World::new();
    world.register_component::<Animator3D>("Animator3D");
    let registry = migrated_registry();
    let descriptor = registry.get_by_name("Animator3D").unwrap();

    let integer_speed_entity = world.spawn();
    let mut integer_speed = Table::new();
    integer_speed.insert("Speed".to_string(), Value::Integer(2));
    (descriptor.deserialize_fn)(
        &mut world,
        integer_speed_entity,
        &Value::Table(integer_speed),
    )
    .unwrap();
    assert_eq!(
        world
            .get_component::<Animator3D>(integer_speed_entity)
            .unwrap()
            .speed,
        2.0
    );

    for speed in [f64::INFINITY, f64::NAN] {
        let entity = world.spawn();
        let mut table = Table::new();
        table.insert("Speed".to_string(), Value::Float(speed));
        let result = (descriptor.deserialize_fn)(&mut world, entity, &Value::Table(table));
        assert!(result.is_err(), "Speed {speed} must be rejected");
        assert!(world.get_component::<Animator3D>(entity).is_none());
    }

    let lod_entity = world.spawn();
    let mut lod = Table::new();
    lod.insert("LodLevel".to_string(), Value::Integer(256));
    let result = (descriptor.deserialize_fn)(&mut world, lod_entity, &Value::Table(lod));
    assert!(result.is_err());
    assert!(world.get_component::<Animator3D>(lod_entity).is_none());
}

#[test]
fn morph_weights_reject_malformed_arrays() {
    assert_morph_weights_error(
        Value::Table(Table::new()),
        "field 'Weights' must be an array",
    );
    assert_morph_weights_error(
        Value::Array(vec![Value::Float(1.0)]),
        "field 'Weights[0]' must be a table",
    );

    let mut missing_name = Table::new();
    missing_name.insert("Weight".to_string(), Value::Float(1.0));
    assert_morph_weights_error(
        Value::Array(vec![Value::Table(missing_name)]),
        "field 'Weights[0].Name' must be a string",
    );

    let mut non_string_name = Table::new();
    non_string_name.insert("Name".to_string(), Value::Integer(1));
    non_string_name.insert("Weight".to_string(), Value::Float(1.0));
    assert_morph_weights_error(
        Value::Array(vec![Value::Table(non_string_name)]),
        "field 'Weights[0].Name' must be a string",
    );

    let mut missing_weight = Table::new();
    missing_weight.insert("Name".to_string(), Value::String("Smile".to_string()));
    assert_morph_weights_error(
        Value::Array(vec![Value::Table(missing_weight)]),
        "field 'Weights[0].Weight' must be a float",
    );

    let mut non_float_weight = Table::new();
    non_float_weight.insert("Name".to_string(), Value::String("Smile".to_string()));
    non_float_weight.insert("Weight".to_string(), Value::Integer(1));
    assert_morph_weights_error(
        Value::Array(vec![Value::Table(non_float_weight)]),
        "field 'Weights[0].Weight' must be a float",
    );
}
