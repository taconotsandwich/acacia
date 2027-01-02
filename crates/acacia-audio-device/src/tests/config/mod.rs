use acacia_app::SettingsError;
use acacia_app::{AuthoringSettingsProvider, SettingsProvider};
use acacia_audio_clock::AudioSendTap;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_mixer::config::AudioConfigInternal;
use acacia_audio_mixer::{
    config::AudioBusConfig, config::AudioMixerSettings, config::AudioSendConfig, config::AudioSidechainConfig,
    config::AudioVcaConfig, config::db_to_linear,
};
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_binary::{Table, Value};

mod concurrency;

#[test]
fn mixer_layout_round_trips_and_rejects_invalid_speaker_definitions() {
    for layout in [
        acacia_audio_core::AudioSpeakerLayout::surround_7_1_4(),
        acacia_audio_core::AudioSpeakerLayout::discrete(64).unwrap(),
        acacia_audio_core::AudioSpeakerLayout::new(vec![
            acacia_audio_core::AudioSpeaker::FrontRight,
            acacia_audio_core::AudioSpeaker::FrontLeft,
        ])
        .unwrap(),
    ] {
        let config = AudioMixerSettings {
            mix_layout: Some(layout.clone()),
            ..Default::default()
        };
        let table = config.to_value_table().unwrap();
        assert_eq!(
            AudioMixerSettings::from_value_table(&table).unwrap().mix_layout,
            Some(layout.clone())
        );
        let encoded = toml::to_string(&config).unwrap();
        assert_eq!(
            toml::from_str::<AudioMixerSettings>(&encoded).unwrap().mix_layout,
            Some(layout)
        );
    }
    assert_eq!(
        AudioMixerSettings::from_value_table(&Table::new()).unwrap().mix_layout,
        None
    );
    for input in [
        r#"mix_layout = { kind = "discrete", channels = 65 }"#,
        r#"mix_layout = { kind = "speakers", speakers = ["front_left", "front_left"] }"#,
    ] {
        let table: Table = toml::from_str(input).unwrap();
        assert!(AudioMixerSettings::from_value_table(&table).is_err());
    }
}

#[test]
fn default_sample_rate_is_48000() {
    let config = AudioMixerSettings::default();
    assert_eq!(config.sample_rate, 48000);
}

#[test]
fn default_bus_names() {
    let config = AudioMixerSettings::default();
    assert_eq!(config.buses[0].name, "Music");
    assert_eq!(config.buses[1].name, "SFX");
    assert_eq!(config.buses[2].name, "Voice");
    assert_eq!(config.buses[3].name, "UI");
}

#[test]
fn default_speed_of_sound_is_343() {
    let config = AudioMixerSettings::default();
    assert!((config.speed_of_sound - 343.0).abs() < f32::EPSILON);
}

#[test]
fn default_voice_counts() {
    let config = AudioMixerSettings::default();
    assert_eq!(config.physical_voices, 64);
    assert_eq!(config.virtual_voices, 512);
}

#[test]
fn default_command_queue_capacity_is_4096() {
    assert_eq!(AudioMixerSettings::default().command_queue_capacity, 4096);
}

#[test]
fn serde_round_trip() {
    let config = AudioMixerSettings {
        sample_rate: 44100,
        buffer_size: 256,
        physical_voices: 32,
        virtual_voices: 256,
        command_queue_capacity: 128,
        stream_ring_ms: 750,
        stream_decode_frames: 2048,
        stream_read_chunk_bytes: 512,
        stream_refill_percent: 73,
        stream_prebuffer_percent: 51,
        max_stream_voices: 8,
        speed_of_sound: 340.0,
        buses: vec![AudioBusConfig {
            name: "Master".into(),
            volume_db: -3.0,
            ..AudioBusConfig::default()
        }],
        ..AudioMixerSettings::default()
    };
    let json = serde_json::to_string(&config).unwrap();
    let deserialized: AudioMixerSettings = serde_json::from_str(&json).unwrap();
    assert_eq!(config, deserialized);
}

#[test]
fn settings_preserve_stream_thresholds_and_reject_unreachable_prebuffering() {
    let table: Table = toml::from_str("stream_refill_percent = 73\nstream_prebuffer_percent = 51").unwrap();
    let config = AudioMixerSettings::from_value_table(&table).unwrap();
    assert_eq!(
        (config.stream_refill_percent, config.stream_prebuffer_percent),
        (73, 51)
    );
    assert_eq!(
        AudioMixerSettings::from_value_table(&config.to_value_table().unwrap()).unwrap(),
        config
    );
    for (refill, prebuffer) in [(0, 0), (101, 25), (50, 51), (100, 101)] {
        let table: Table = toml::from_str(&format!(
            "stream_refill_percent = {refill}\nstream_prebuffer_percent = {prebuffer}"
        ))
        .unwrap();
        assert!(AudioMixerSettings::from_value_table(&table).is_err());
    }
}

#[test]
fn settings_reject_invalid_types_ranges_and_unsigned_overflow() {
    let mut wrong_type = Table::new();
    wrong_type.insert("sample_rate".to_string(), Value::String("48000".to_string()));
    assert!(AudioMixerSettings::from_value_table(&wrong_type).is_err());

    let mut negative = Table::new();
    negative.insert("buffer_size".to_string(), Value::Integer(-1));
    assert!(AudioMixerSettings::from_value_table(&negative).is_err());

    let mut overflow = Table::new();
    overflow.insert("physical_voices".to_string(), Value::Integer(i64::from(u32::MAX) + 1));
    assert!(AudioMixerSettings::from_value_table(&overflow).is_err());

    let mut zero = Table::new();
    zero.insert("sample_rate".to_string(), Value::Integer(0));
    assert!(AudioMixerSettings::from_value_table(&zero).is_err());

    let mut reversed_voice_limits = Table::new();
    reversed_voice_limits.insert("physical_voices".to_string(), Value::Integer(64));
    reversed_voice_limits.insert("virtual_voices".to_string(), Value::Integer(32));
    assert!(AudioMixerSettings::from_value_table(&reversed_voice_limits).is_err());

    let mut zero_command_capacity = Table::new();
    zero_command_capacity.insert("command_queue_capacity".to_string(), Value::Integer(0));
    assert!(AudioMixerSettings::from_value_table(&zero_command_capacity).is_err());
}

#[test]
fn settings_preserve_authored_bus_data() {
    let table: Table = toml::from_str(
        r#"
[[buses]]
name = "Ambience"
volume_db = -2.5
"#,
    )
    .unwrap();

    let config = AudioMixerSettings::from_value_table(&table).unwrap();

    assert_eq!(
        config.buses,
        vec![AudioBusConfig {
            name: "Ambience".to_string(),
            volume_db: -2.5,
            ..AudioBusConfig::default()
        }]
    );

    let serialized = config.to_value_table().unwrap();
    let restored = AudioMixerSettings::from_value_table(&serialized).unwrap();
    assert_eq!(restored.buses, config.buses);
}

#[test]
fn settings_round_trip_routing_effects_and_sidechains() {
    let mut config = AudioMixerSettings::default();
    config.buses[0].id = Some(42);
    config.buses[0].vca = Some("Game".into());
    config.buses[0]
        .effects
        .push(acacia_audio_effects::effects::AudioEffectConfig::Gain { gain_db: -3.0 });
    config.buses[0].sidechain = Some(AudioSidechainConfig {
        key_bus: "Voice".into(),
        ..Default::default()
    });
    config.vcas.push(AudioVcaConfig {
        name: "Game".into(),
        volume_db: -6.0,
    });
    config.sends.push(AudioSendConfig {
        source: "SFX".into(),
        target: "Music".into(),
        level: 0.2,
        tap: AudioSendTap::PreFader,
    });
    config.master.volume_db = -1.0;
    let table = config.to_value_table().unwrap();
    assert_eq!(AudioMixerSettings::from_value_table(&table).unwrap(), config);
    config.buses[2].sidechain = Some(AudioSidechainConfig {
        key_bus: "Music".into(),
        ..Default::default()
    });
    assert!(config.to_value_table().is_err());
}

#[test]
fn programmatic_invalid_config_is_rejected_before_world_mutation() {
    let invalid = AudioMixerSettings {
        sample_rate: 0,
        ..AudioMixerSettings::default()
    };
    let original = AudioMixerSettings::default();
    let mut world = acacia_ecs::World::new();
    world.insert_resource(original.clone());

    assert!(invalid.prepare_apply(&world).is_err());
    assert_eq!(&*world.resource::<AudioMixerSettings>(), &original);
}

#[test]
fn db_to_linear_zero_db_is_one() {
    assert!((db_to_linear(0.0) - 1.0).abs() < f32::EPSILON);
}

#[test]
fn db_to_linear_minus_80_is_zero() {
    assert_eq!(db_to_linear(-80.0), 0.0);
}

#[test]
fn db_to_linear_below_minus_80_is_zero() {
    assert_eq!(db_to_linear(-100.0), 0.0);
}

#[test]
fn db_to_linear_minus_6_is_approximately_half() {
    let linear = db_to_linear(-6.0);
    assert!((linear - 0.501_187).abs() < 1e-4, "got {linear}");
}

#[test]
fn output_device_defaults_to_the_host_default() {
    assert_eq!(AudioMixerSettings::default().output_device, None);
    assert!(
        !AudioMixerSettings::default()
            .to_value_table()
            .unwrap()
            .contains_key("output_device")
    );
}

#[test]
fn output_device_round_trips_through_serde_and_settings() {
    let config = AudioMixerSettings {
        output_device: Some("host:dev".into()),
        ..AudioMixerSettings::default()
    };
    let json = serde_json::to_string(&config).unwrap();
    let deserialized: AudioMixerSettings = serde_json::from_str(&json).unwrap();
    assert_eq!(deserialized.output_device.as_deref(), Some("host:dev"));

    let table = config.to_value_table().unwrap();
    assert_eq!(table.get("output_device"), Some(&Value::String("host:dev".into())));
    assert_eq!(
        AudioMixerSettings::from_value_table(&table).unwrap().output_device,
        config.output_device
    );
}

#[test]
fn an_empty_output_device_in_settings_means_the_host_default() {
    let mut blank = Table::new();
    blank.insert("output_device".to_string(), Value::String("  ".to_string()));
    assert_eq!(
        AudioMixerSettings::from_value_table(&blank).unwrap().output_device,
        None
    );

    let mut wrong_type = Table::new();
    wrong_type.insert("output_device".to_string(), Value::Integer(3));
    assert!(AudioMixerSettings::from_value_table(&wrong_type).is_err());
}

#[test]
fn validation_rejects_a_blank_output_device() {
    let config = AudioMixerSettings {
        output_device: Some(String::new()),
        ..AudioMixerSettings::default()
    };
    assert!(matches!(
        config.validate(),
        Err(SettingsError::InvalidValue { field, .. }) if field == "output_device"
    ));
}

#[test]
fn settings_validate_live_file_read_chunk_limits() {
    for bytes in [256, 512, 131_072, 1_048_576] {
        let table: Table = toml::from_str(&format!("stream_read_chunk_bytes = {bytes}")).unwrap();
        let config = AudioMixerSettings::from_value_table(&table).unwrap();
        assert_eq!(config.stream_read_chunk_bytes, bytes);
        assert_eq!(
            AudioMixerSettings::from_value_table(&config.to_value_table().unwrap()).unwrap(),
            config
        );
    }
    for bytes in [0, 255, 1_048_577, u32::MAX] {
        let table: Table = toml::from_str(&format!("stream_read_chunk_bytes = {bytes}")).unwrap();
        assert!(AudioMixerSettings::from_value_table(&table).is_err());
    }
}

fn retired_bus_config() -> AudioMixerSettings {
    let table: Table = toml::from_str(
        r#"
            [[retired_buses]]
            id = 1
            name = "OldMusic"
            replacement = "Music"

            [[retired_buses]]
            id = 3

            [[buses]]
            name = "Music"

            [[buses]]
            name = "SFX"
        "#,
    )
    .unwrap();
    AudioMixerSettings::from_value_table(&table).unwrap()
}

#[test]
fn a_retired_id_is_not_handed_to_a_bus_without_an_explicit_id() {
    let config = retired_bus_config();
    let (sender, _receiver) = crossbeam_channel::bounded(1);
    let state = crate::AudioState::new(sender, &config);
    let mixer = crate::AudioMixer::new(state.mixer_parts(), &config).unwrap();

    assert_eq!(mixer.find_bus("Master"), Some(acacia_audio_core::AudioBusId::MASTER));
    assert_eq!(
        mixer.find_bus("Music"),
        Some(acacia_audio_core::AudioBusId::from_raw(2))
    );
    assert_eq!(mixer.find_bus("SFX"), Some(acacia_audio_core::AudioBusId::from_raw(4)));
}

#[test]
fn retired_buses_survive_a_settings_save() {
    let config = retired_bus_config();
    assert_eq!(config.retired_buses.len(), 2);
    assert_eq!(
        AudioMixerSettings::from_value_table(&config.to_value_table().unwrap()).unwrap(),
        config
    );
}

#[test]
fn settings_refuse_the_retired_ids_the_generators_refuse() {
    for source in [
        "[[retired_buses]]\nid = 0\n",
        "[[retired_buses]]\nid = 5\n\n[[retired_buses]]\nid = 5\n",
        "[[retired_buses]]\nid = 5\n\n[[buses]]\nname = \"Music\"\nid = 5\n",
    ] {
        let table: Table = toml::from_str(source).unwrap();
        assert!(
            AudioMixerSettings::from_value_table(&table).is_err(),
            "accepted {source}"
        );
    }
}
