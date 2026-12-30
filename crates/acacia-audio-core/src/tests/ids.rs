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
    let a = AudioBusId(1);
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
    map.insert(AudioBusId(0), "master");
    map.insert(AudioBusId(1), "sfx");
    assert_eq!(map.get(&AudioBusId(0)), Some(&"master"));
    assert_eq!(map.get(&AudioBusId(3)), None);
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

#[test]
fn a_raw_value_names_the_same_bus_and_priority() {
    assert_eq!(AudioBusId::from(3), AudioBusId(3));
    assert_eq!(AudioPriority::from(10), AudioPriority(10));
}

#[test]
fn a_higher_priority_orders_after_a_lower_one() {
    assert!(AudioPriority(200) > AudioPriority(10));
}

#[test]
fn default_bus_id_constants_match_csharp_bus_ids() {
    let expected = [
        ("Master", AudioBusId::MASTER, 0u32),
        ("Music", AudioBusId::MUSIC, 1u32),
        ("Sfx", AudioBusId::SFX, 2u32),
        ("Voice", AudioBusId::VOICE, 3u32),
        ("UI", AudioBusId::UI, 4u32),
    ];
    let csharp = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dotnet/Acacia/Engine/Audio/AudioBusId.cs"),
    )
    .expect("read C# AudioBusId.cs");
    for (csharp_name, constant, raw) in expected {
        assert_eq!(constant, AudioBusId(raw));
        let needle = format!("public static AudioBusId {csharp_name} => new({raw});");
        assert!(csharp.contains(&needle), "C# AudioBusId.cs is missing `{needle}`");
    }
}
