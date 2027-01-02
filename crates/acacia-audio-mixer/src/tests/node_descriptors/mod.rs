use super::*;
use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_node::NodeComponent;

use crate::components::AudioSourceComponent;

fn source_registry() -> NodeComponentRegistry {
    let mut registry = NodeComponentRegistry::new();
    register_audio_source_3d_descriptor(&mut registry);
    register_audio_source_2d_descriptor(&mut registry);
    registry
}

fn full_source_table(sound_id: AssetId) -> Table {
    let mut table = Table::new();
    table.insert("ListenerMask".into(), Value::Integer(129));
    table.insert("ListenerBlend".into(), Value::String("Weighted".into()));
    table.insert("Sound".to_string(), Value::String(sound_id.to_string()));
    table.insert("Bus".to_string(), Value::Integer(7));
    table.insert("Volume".to_string(), Value::Float(0.75));
    table.insert("PlaybackRate".to_string(), Value::Float(1.25));
    table.insert("Tempo".into(), Value::Float(0.75));
    table.insert("TransposeSemitones".into(), Value::Float(7.0));
    table.insert("TimeStretchQuality".into(), Value::String("LowLatency".into()));
    table.insert("Pan".to_string(), Value::Float(-0.5));
    table.insert("MinDistance".to_string(), Value::Float(2.0));
    table.insert("MaxDistance".to_string(), Value::Float(64.0));
    table.insert("AudioAttenuationMode".to_string(), Value::String("Custom".to_string()));
    table.insert("Looping".to_string(), Value::Boolean(true));
    table.insert("PlayOnStart".to_string(), Value::Boolean(true));
    table.insert("ConeEnabled".into(), Value::Boolean(true));
    for (key, value) in [
        ("ConeInnerAngle", 60.0),
        ("ConeOuterAngle", 120.0),
        ("ConeOuterGain", 0.25),
        ("Occlusion", 0.5),
        ("Obstruction", 0.25),
    ] {
        table.insert(key.into(), acacia_binary::f32_to_value(value));
    }
    table
}

fn default_source_table() -> Table {
    let mut table = Table::new();
    table.insert("ListenerMask".into(), Value::Integer(255));
    table.insert("ListenerBlend".into(), Value::String("Nearest".into()));
    table.insert("Bus".to_string(), Value::Integer(0));
    table.insert("Volume".to_string(), Value::Float(1.0));
    table.insert("PlaybackRate".to_string(), Value::Float(1.0));
    table.insert("Tempo".into(), Value::Float(1.0));
    table.insert("TransposeSemitones".into(), Value::Float(0.0));
    table.insert("TimeStretchQuality".into(), Value::String("Balanced".into()));
    table.insert("Pan".to_string(), Value::Float(0.0));
    table.insert("MinDistance".to_string(), Value::Float(1.0));
    table.insert("MaxDistance".to_string(), Value::Float(100.0));
    table.insert(
        "AudioAttenuationMode".to_string(),
        Value::String("InverseSquared".to_string()),
    );
    table.insert("Looping".to_string(), Value::Boolean(false));
    table.insert("PlayOnStart".to_string(), Value::Boolean(false));
    table.insert("ConeEnabled".into(), Value::Boolean(false));
    for (key, value) in [
        ("ConeInnerAngle", std::f32::consts::TAU),
        ("ConeOuterAngle", std::f32::consts::TAU),
        ("ConeOuterGain", 1.0),
        ("Occlusion", 0.0),
        ("Obstruction", 0.0),
    ] {
        table.insert(key.into(), acacia_binary::f32_to_value(value));
    }
    table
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
        settings.listeners,
        acacia_audio_spatial::spatial::listeners::AudioListenerSelection::default()
            .with_mask(129)
            .with_blend(acacia_audio_spatial::spatial::listeners::AudioListenerBlend::Weighted)
    );
    assert_eq!(settings.sound.as_ref().map(|sound| sound.id()), Some(sound_id));
    assert!(settings.instances.is_empty());
    assert_eq!(settings.bus, AudioBusId::from_raw(7));
    assert_eq!(settings.volume, 0.75);
    assert_eq!(settings.playback_rate, 1.25);
    assert_eq!(
        settings.time_stretch,
        acacia_audio_voice::voice::time_stretch::AudioTimeStretchOptions::default()
            .with_tempo(0.75)
            .with_transpose_semitones(7.0)
            .with_quality(acacia_audio_voice::voice::time_stretch::AudioTimeStretchQuality::LowLatency)
    );
    assert_eq!(settings.pan, -0.5);
    assert_eq!(settings.min_distance, 2.0);
    assert_eq!(settings.max_distance, 64.0);
    match &settings.attenuation_model {
        AudioAttenuationMode::Custom { curve } => assert!(curve.is_empty()),
        model => panic!("expected Custom attenuation, got {model:?}"),
    }
    assert!(settings.looping);
    assert!(settings.play_on_start);

    let encoded = (descriptor.serialize_fn.as_ref().unwrap())(&world, entity)
        .unwrap()
        .unwrap();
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
    assert_eq!(settings.bus, AudioBusId::MASTER);
    assert_eq!(settings.volume, 1.0);
    assert_eq!(settings.playback_rate, 1.0);
    assert_eq!(
        settings.time_stretch,
        acacia_audio_voice::voice::time_stretch::AudioTimeStretchOptions::default()
    );
    assert_eq!(
        settings.listeners,
        acacia_audio_spatial::spatial::listeners::AudioListenerSelection::default()
    );
    assert_eq!(settings.pan, 0.0);
    assert_eq!(settings.min_distance, 1.0);
    assert_eq!(settings.max_distance, 100.0);
    assert!(matches!(
        settings.attenuation_model,
        AudioAttenuationMode::InverseSquared
    ));
    assert!(!settings.looping);
    assert!(!settings.play_on_start);

    let expected = Value::Table(default_source_table());
    let encoded = (descriptor.serialize_fn.as_ref().unwrap())(&world, entity)
        .unwrap()
        .unwrap();
    let encoded_table = encoded.as_table().unwrap();
    assert!(!encoded_table.contains_key("Sound"));
    assert_eq!(encoded, expected);

    let default_value = T::default_component_value();
    let default_table = default_value.as_table().unwrap();
    assert!(!default_table.contains_key("Sound"));
    assert_eq!(default_value, expected);
}

#[test]
fn source_descriptors_round_trip_the_complete_on_disk_table() {
    let registry = source_registry();
    let sound_id = AssetId::new();
    let authored = full_source_table(sound_id);

    assert_full_round_trip::<AudioSource3D>(&registry, "AudioSource3D", sound_id, &authored);
    assert_full_round_trip::<AudioSource2D>(&registry, "AudioSource2D", sound_id, &authored);
}

#[test]
fn source_processing_rejects_invalid_authored_controls() {
    let registry = source_registry();
    let mut world = World::new();
    world.register_component::<AudioSource3D>("AudioSource3D");
    world.register_component::<AudioSource2D>("AudioSource2D");
    let entity = world.spawn();
    for name in ["AudioSource3D", "AudioSource2D"] {
        let descriptor = registry.get_by_name(name).unwrap();
        for (key, value) in [
            ("ListenerMask", Value::Integer(-1)),
            ("ListenerMask", Value::Integer(256)),
            ("ListenerBlend", Value::String("Unknown".into())),
            ("Tempo", Value::Float(0.0)),
            ("Tempo", Value::Float(f64::NAN)),
            ("TransposeSemitones", Value::Float(25.0)),
            ("TimeStretchQuality", Value::String("Unknown".into())),
        ] {
            let table = [(key.into(), value)].into_iter().collect();
            assert!((descriptor.deserialize_fn)(&mut world, entity, &Value::Table(table)).is_err());
        }
    }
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
    register_audio_source_3d_descriptor(&mut registry);
    register_audio_source_2d_descriptor(&mut registry);

    assert!(registry.get_by_name("AudioSource3D").is_some());
    assert!(registry.get_by_name("AudioSource2D").is_some());
}
