use super::*;
use crate::engine::RawId as _;
use std::collections::HashMap;

#[test]
fn voice_id_copy_and_eq() {
    let a = AudioVoiceId::from_raw(42);
    let b = a;
    assert_eq!(a, b);
}

#[test]
fn bus_id_copy_and_eq() {
    let a = AudioBusId::from_raw(1);
    let b = a;
    assert_eq!(a, b);
}

#[test]
fn voice_id_hash_map_lookup() {
    let mut map = HashMap::new();
    map.insert(AudioVoiceId::from_raw(1), "first");
    map.insert(AudioVoiceId::from_raw(2), "second");
    assert_eq!(map.get(&AudioVoiceId::from_raw(1)), Some(&"first"));
    assert_eq!(map.get(&AudioVoiceId::from_raw(99)), None);
}

#[test]
fn bus_id_hash_map_lookup() {
    let mut map = HashMap::new();
    map.insert(AudioBusId::MASTER, "master");
    map.insert(AudioBusId::from_raw(1), "sfx");
    assert_eq!(map.get(&AudioBusId::MASTER), Some(&"master"));
    assert_eq!(map.get(&AudioBusId::from_raw(3)), None);
}

#[test]
fn audio_error_display_variants() {
    let e = AudioError::UnsupportedFormat("mp3".into());
    assert!(e.to_string().contains("mp3"));

    let e = AudioError::Decode("bad frame".into());
    assert!(e.to_string().contains("bad frame"));

    let e = AudioError::SeekOutOfRange {
        requested: 100,
        total: 50,
    };
    assert!(e.to_string().contains("100"));
    assert!(e.to_string().contains("50"));

    let e = AudioError::NoVoiceSlot;
    assert!(e.to_string().contains("no voice slot"));

    let e = AudioError::InvalidBus("nonexistent".into());
    assert!(e.to_string().contains("nonexistent"));
}

#[test]
fn voice_id_display() {
    assert_eq!(AudioVoiceId::from_raw(7).to_string(), "AudioVoiceId(7)");
}

#[test]
fn an_id_gives_back_the_raw_value_it_was_made_from() {
    assert_eq!(AudioVoiceId::from_raw(7).raw(), 7);
    assert_eq!(AudioBusId::from_raw(3), AudioBusId::VOICE);
    assert_eq!(AudioVcaId::from_raw(2).raw(), 2);
    assert_eq!(AudioVcaId::from_raw(2).to_string(), "AudioVcaId(2)");
}

#[test]
fn a_priority_keeps_its_value_and_defaults_to_the_middle() {
    assert_eq!(AudioPriority::new(10).value(), 10);
    assert_eq!(AudioPriority::default(), AudioPriority::new(128));
}

#[test]
fn a_higher_priority_orders_after_a_lower_one() {
    assert!(AudioPriority::new(200) > AudioPriority::new(10));
}

#[test]
fn the_default_buses_have_the_ids_of_the_default_mixer_settings() {
    let raw = [
        AudioBusId::MASTER,
        AudioBusId::MUSIC,
        AudioBusId::SFX,
        AudioBusId::VOICE,
        AudioBusId::UI,
    ]
    .map(AudioBusId::raw);
    assert_eq!(raw, [0, 1, 2, 3, 4]);
}
