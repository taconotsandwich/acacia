use super::*;
use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_node::NodeComponent;

use crate::components::AudioSourceComponent;

const SOURCE_KEYS: [&str; 10] = [
    "Sound",
    "Bus",
    "Volume",
    "Pitch",
    "Pan",
    "MinDistance",
    "MaxDistance",
    "AttenuationModel",
    "LoopEnabled",
    "PlayOnStart",
];

const DEFAULT_SOURCE_KEYS: [&str; 9] = [
    "Bus",
    "Volume",
    "Pitch",
    "Pan",
    "MinDistance",
    "MaxDistance",
    "AttenuationModel",
    "LoopEnabled",
    "PlayOnStart",
];

fn source_registry() -> NodeComponentRegistry {
    let mut registry = NodeComponentRegistry::new();
    register_audio_source3d_descriptor(&mut registry);
    register_audio_source2d_descriptor(&mut registry);
    registry
}

fn full_source_table(sound_id: AssetId) -> Table {
    let mut table = Table::new();
    table.insert("Sound".to_string(), Value::String(sound_id.to_string()));
    table.insert("Bus".to_string(), Value::Integer(7));
    table.insert("Volume".to_string(), Value::Float(0.75));
    table.insert("Pitch".to_string(), Value::Float(1.25));
    table.insert("Pan".to_string(), Value::Float(-0.5));
    table.insert("MinDistance".to_string(), Value::Float(2.0));
    table.insert("MaxDistance".to_string(), Value::Float(64.0));
    table.insert(
        "AttenuationModel".to_string(),
        Value::String("Custom".to_string()),
    );
    table.insert("LoopEnabled".to_string(), Value::Boolean(true));
    table.insert("PlayOnStart".to_string(), Value::Boolean(true));
    table
}

fn default_source_table() -> Table {
    let mut table = Table::new();
    table.insert("Bus".to_string(), Value::Integer(0));
    table.insert("Volume".to_string(), Value::Float(1.0));
    table.insert("Pitch".to_string(), Value::Float(1.0));
    table.insert("Pan".to_string(), Value::Float(0.0));
    table.insert("MinDistance".to_string(), Value::Float(1.0));
    table.insert("MaxDistance".to_string(), Value::Float(100.0));
    table.insert(
        "AttenuationModel".to_string(),
        Value::String("InverseSquared".to_string()),
    );
    table.insert("LoopEnabled".to_string(), Value::Boolean(false));
    table.insert("PlayOnStart".to_string(), Value::Boolean(false));
    table
}

fn assert_exact_keys(table: &Table, expected: &[&str]) {
    assert_eq!(table.len(), expected.len());
    for key in expected {
        assert!(table.contains_key(*key), "missing key {key}");
    }
}

fn assert_full_round_trip<T>(
    registry: &NodeComponentRegistry,
    component_name: &'static str,
    sound_id: AssetId,
    authored: &Table,
) where
    T: AudioSourceComponent,
{
    let mut world = World::new();
    world.register_component::<T>(component_name);
    let entity = world.spawn();
    let descriptor = registry.get_by_name(component_name).unwrap();

    (descriptor.deserialize_fn)(&mut world, entity, &Value::Table(authored.clone())).unwrap();

    let component = world.get_component::<T>(entity).unwrap();
    let settings = component.settings();
    assert_eq!(settings.sound_id, Some(sound_id));
    assert_eq!(
        settings.sound.as_ref().map(|sound| sound.id()),
        Some(sound_id)
    );
    assert!(settings.instances.is_empty());
    assert_eq!(settings.bus, BusId(7));
    assert_eq!(settings.volume, 0.75);
    assert_eq!(settings.pitch, 1.25);
    assert_eq!(settings.pan, -0.5);
    assert_eq!(settings.min_distance, 2.0);
    assert_eq!(settings.max_distance, 64.0);
    match &settings.attenuation_model {
        AttenuationModel::Custom { curve } => assert!(curve.is_empty()),
        model => panic!("expected Custom attenuation, got {model:?}"),
    }
    assert!(settings.loop_enabled);
    assert!(settings.play_on_start);
    assert!(settings.play_on_start_clip.is_none());

    let encoded = (descriptor.serialize_fn.as_ref().unwrap())(&world, entity)
        .unwrap()
        .unwrap();
    assert_exact_keys(encoded.as_table().unwrap(), &SOURCE_KEYS);
    assert_eq!(encoded, Value::Table(authored.clone()));
}

fn assert_defaults<T>(registry: &NodeComponentRegistry, component_name: &'static str)
where
    T: AudioSourceComponent + NodeComponent,
{
    let mut world = World::new();
    world.register_component::<T>(component_name);
    let entity = world.spawn();
    let descriptor = registry.get_by_name(component_name).unwrap();

    (descriptor.deserialize_fn)(&mut world, entity, &Value::Table(Table::new())).unwrap();

    let component = world.get_component::<T>(entity).unwrap();
    let settings = component.settings();
    assert!(settings.sound_id.is_none());
    assert!(settings.sound.is_none());
    assert!(settings.instances.is_empty());
    assert_eq!(settings.bus, BusId(0));
    assert_eq!(settings.volume, 1.0);
    assert_eq!(settings.pitch, 1.0);
    assert_eq!(settings.pan, 0.0);
    assert_eq!(settings.min_distance, 1.0);
    assert_eq!(settings.max_distance, 100.0);
    assert!(matches!(
        settings.attenuation_model,
        AttenuationModel::InverseSquared
    ));
    assert!(!settings.loop_enabled);
    assert!(!settings.play_on_start);
    assert!(settings.play_on_start_clip.is_none());

    let expected = Value::Table(default_source_table());
    let encoded = (descriptor.serialize_fn.as_ref().unwrap())(&world, entity)
        .unwrap()
        .unwrap();
    let encoded_table = encoded.as_table().unwrap();
    assert_exact_keys(encoded_table, &DEFAULT_SOURCE_KEYS);
    assert!(!encoded_table.contains_key("Sound"));
    assert_eq!(encoded, expected);

    let default_value = T::default_component_value();
    let default_table = default_value.as_table().unwrap();
    assert_exact_keys(default_table, &DEFAULT_SOURCE_KEYS);
    assert!(!default_table.contains_key("Sound"));
    assert_eq!(default_value, expected);
}

#[test]
fn source_descriptors_round_trip_the_complete_on_disk_table() {
    let registry = source_registry();
    let sound_id = AssetId::new();
    let authored = full_source_table(sound_id);

    assert_exact_keys(&authored, &SOURCE_KEYS);
    assert_full_round_trip::<AudioSource3D>(&registry, "AudioSource3D", sound_id, &authored);
    assert_full_round_trip::<AudioSource2D>(&registry, "AudioSource2D", sound_id, &authored);
}

#[test]
fn source_descriptors_decode_and_reencode_the_spec_defaults() {
    let registry = source_registry();

    assert_defaults::<AudioSource3D>(&registry, "AudioSource3D");
    assert_defaults::<AudioSource2D>(&registry, "AudioSource2D");
}

#[test]
fn source_registration_is_idempotent() {
    let mut registry = source_registry();
    register_audio_source3d_descriptor(&mut registry);
    register_audio_source2d_descriptor(&mut registry);

    assert!(registry.get_by_name("AudioSource3D").is_some());
    assert!(registry.get_by_name("AudioSource2D").is_some());
}
