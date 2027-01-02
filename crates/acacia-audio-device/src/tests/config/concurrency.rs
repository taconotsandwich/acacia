use acacia_app::SettingsError;
use acacia_app::{AuthoringSettingsProvider, SettingsProvider};
use acacia_audio_clock::AudioFade;
use acacia_audio_effects::CurveShape;
use acacia_audio_mixer::config::AudioConfigInternal;
use acacia_audio_mixer::{config::AudioMixerSettings, config::ConcurrencyGroupConfig};
use acacia_audio_mixer::{
    event::concurrency::AudioConcurrencyRule, event::concurrency::AudioConcurrencySettings,
    event::ducking::AudioConcurrencyDucking, event::ducking::AudioDuckingMode,
};

fn group(name: &str) -> ConcurrencyGroupConfig {
    ConcurrencyGroupConfig {
        name: name.to_string(),
        settings: AudioConcurrencySettings::default(),
    }
}

fn mixer(concurrency: Vec<ConcurrencyGroupConfig>) -> AudioMixerSettings {
    AudioMixerSettings {
        concurrency,
        ..Default::default()
    }
}

#[test]
fn settings_round_trip_every_value_of_a_group() {
    let config = mixer(vec![ConcurrencyGroupConfig {
        name: "Steps".to_string(),
        settings: AudioConcurrencySettings {
            max_count: 3,
            rule: AudioConcurrencyRule::StopLowestPriorityThenPreventNew,
            limit_to_owner: true,
            retrigger_seconds: 0.25,
            steal_fade: AudioFade {
                seconds: 0.5,
                shape: CurveShape::SCurve,
            },
            ducking: AudioConcurrencyDucking {
                volume_scale: 0.5,
                mode: AudioDuckingMode::Priority,
                attack_seconds: 0.125,
                recovery_seconds: 0.75,
                can_recover: false,
            },
        },
    }]);
    let table = config.to_value_table().unwrap();
    let back = AudioMixerSettings::from_value_table(&table).unwrap();
    assert_eq!(back.concurrency, config.concurrency);
}

#[test]
fn a_mixer_with_no_groups_writes_no_key() {
    let table = mixer(Vec::new()).to_value_table().unwrap();
    assert!(!table.contains_key("concurrency"));
}

#[test]
fn a_group_may_leave_out_what_has_a_default() {
    let table = acacia_app::decode_authored_settings_table(b"[[concurrency]]\nname = \"Steps\"\n").unwrap();
    let config = AudioMixerSettings::from_value_table(&table).unwrap();
    assert_eq!(config.concurrency, vec![group("Steps")]);

    let partial = acacia_app::decode_authored_settings_table(
        b"[[concurrency]]\nname = \"Steps\"\n[concurrency.settings]\nmax_count = 2\n",
    )
    .unwrap();
    let config = AudioMixerSettings::from_value_table(&partial).unwrap();
    assert_eq!(config.concurrency[0].settings.max_count, 2);
    assert_eq!(config.concurrency[0].settings.rule, AudioConcurrencyRule::PreventNew);
}

#[test]
fn settings_refuse_what_the_runtime_would_with_the_field_named() {
    let zero = AudioConcurrencySettings {
        max_count: 0,
        ..Default::default()
    };
    let loud = AudioConcurrencySettings {
        ducking: AudioConcurrencyDucking {
            volume_scale: 2.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let with = |settings| ConcurrencyGroupConfig {
        settings,
        ..group("Steps")
    };
    for (groups, field) in [
        (vec![group(" ")], "concurrency[0]"),
        (vec![group("Steps"), group("Steps")], "concurrency[1]"),
        (vec![with(zero)], "concurrency[0]"),
        (vec![with(loud)], "concurrency[0]"),
        (
            (0..65).map(|index| group(&format!("g{index}"))).collect(),
            "concurrency",
        ),
    ] {
        match mixer(groups).validate() {
            Err(SettingsError::InvalidValue { field: named, .. }) => assert_eq!(named, field),
            other => panic!("{field}: {other:?}"),
        }
    }
    let most = (0..64).map(|index| group(&format!("g{index}"))).collect();
    mixer(most).validate().unwrap();
}
