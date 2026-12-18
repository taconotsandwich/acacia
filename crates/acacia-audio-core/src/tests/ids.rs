use super::*;
use std::collections::HashMap;

#[test]
fn voice_id_copy_and_eq() {
    let a = AudioVoiceId(42);
    let b = a;
    assert_eq!(a, b);
}

#[test]
fn bus_id_copy_and_eq() {
    let a = BusId(1);
    let b = a;
    assert_eq!(a, b);
}

#[test]
fn voice_id_hash_map_lookup() {
    let mut map = HashMap::new();
    map.insert(AudioVoiceId(1), "first");
    map.insert(AudioVoiceId(2), "second");
    assert_eq!(map.get(&AudioVoiceId(1)), Some(&"first"));
    assert_eq!(map.get(&AudioVoiceId(99)), None);
}

#[test]
fn bus_id_hash_map_lookup() {
    let mut map = HashMap::new();
    map.insert(BusId(0), "master");
    map.insert(BusId(1), "sfx");
    assert_eq!(map.get(&BusId(0)), Some(&"master"));
    assert_eq!(map.get(&BusId(3)), None);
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
    assert_eq!(AudioVoiceId(7).to_string(), "AudioVoiceId(7)");
}
