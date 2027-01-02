use acacia_app::AuthoringSettingsProvider;
use acacia_binary::Value;

use super::*;
use crate::AudioBusBindings;
use crate::AudioBusMeter;
use crate::AudioEventParameterFlags;
use crate::AudioEventParameterInfo;
use crate::AudioHdrConfig;
use crate::AudioHdrReleaseMode;
use crate::Automation;
use crate::AutomationTarget;
use crate::ParameterKind;
use crate::config::{
    AudioBusConfig, AudioMixerSettings, AudioRetiredBusConfig, AudioSendConfig, AudioSendTap, AudioSidechainConfig,
    AudioVcaConfig,
};
use acacia_audio_effects::AudioEffectConfig;

fn global(name: &str, kind: ParameterKind) -> AudioEventParameterInfo {
    AudioEventParameterInfo {
        name: name.to_string(),
        kind,
        flags: AudioEventParameterFlags::GLOBAL,
    }
}

/// One of everything the table can hold.
fn every_binding() -> AudioBusBindings {
    let binding = |target| Automation::new("Level", target, vec![(0.0, 0.0), (1.0, 1.0)]);
    AudioBusBindings {
        parameters: vec![
            global(
                "Level",
                ParameterKind::Continuous {
                    min: 0.0,
                    max: 1.0,
                    default: 0.5,
                },
            ),
            global(
                "Loudness",
                ParameterKind::Continuous {
                    min: -60.0,
                    max: 0.0,
                    default: -60.0,
                },
            ),
            global(
                "Steps",
                ParameterKind::Discrete {
                    min: 0,
                    max: 3,
                    default: 1,
                },
            ),
            global(
                "Mood",
                ParameterKind::Labeled {
                    labels: vec!["Calm".to_string(), "Tense".to_string()],
                    default: 0,
                },
            ),
        ],
        bindings: vec![
            binding(AutomationTarget::BusVolume {
                bus: "Music".to_string(),
            })
            .unwrap(),
            binding(AutomationTarget::BusSendLevel {
                bus: "Stems".to_string(),
                target_bus: "Music".to_string(),
            })
            .unwrap(),
            binding(AutomationTarget::BusEffectParam {
                bus: "Rack 0".to_string(),
                slot: 0,
                index: 0,
            })
            .unwrap(),
        ],
        meters: vec![AudioBusMeter {
            bus: "Music".to_string(),
            parameter: "Loudness".to_string(),
            envelope: Default::default(),
        }],
    }
}

fn assert_declared(field: &SettingsFieldDef, stored: &Value, path: &str) {
    match (&field.field_type, stored) {
        (SettingsFieldType::List { element }, Value::Array(items)) => {
            for (index, item) in items.iter().enumerate() {
                assert_declared(element, item, &format!("{path}[{index}]"));
            }
        }
        (SettingsFieldType::Record { fields }, Value::Table(table)) => {
            for (key, value) in table {
                let child = fields
                    .iter()
                    .find(|field| &field.key == key)
                    .unwrap_or_else(|| panic!("the schema declares no {path}.{key}"));
                assert_declared(child, value, &format!("{path}.{key}"));
            }
        }
        (SettingsFieldType::List { .. } | SettingsFieldType::Record { .. }, _) => {
            panic!("{path} is stored in another shape than its schema")
        }
        _ => {}
    }
}

/// An edit reaches only what the schema declares, so a value the file can
/// hold and the schema lacks could not be authored.
#[test]
fn the_schema_declares_every_field_a_mixer_stores() {
    let every_effect = AudioEffectKind::ALL
        .iter()
        .copied()
        .filter_map(|kind| {
            toml::from_str(&format!(
                "type = \"{}\"\nir = \"x\"",
                acacia_audio_effects::engine::effect_name(kind)
            ))
            .ok()
        })
        .chain([toml::from_str("type = \"MultibandDynamics\"\n[top_band]\n").unwrap()])
        .collect::<Vec<AudioEffectConfig>>();
    assert!(every_effect.len() >= 25, "{}", every_effect.len());
    let mut buses = vec![
        AudioBusConfig {
            name: "Music".to_string(),
            id: Some(1),
            vca: Some("Group".to_string()),
            sidechain: Some(AudioSidechainConfig {
                key_bus: "Stems".to_string(),
                ..Default::default()
            }),
            ..Default::default()
        },
        AudioBusConfig {
            name: "Stems".to_string(),
            id: Some(2),
            parent: Some("Music".to_string()),
            ..Default::default()
        },
    ];
    // A bus runs at most eight effects.
    buses.extend(every_effect.chunks(8).enumerate().map(|(index, chain)| AudioBusConfig {
        name: format!("Rack {index}"),
        id: Some(4 + index as u32),
        effects: chain.to_vec(),
        ..Default::default()
    }));
    let window = AudioHdrConfig {
        release_mode: AudioHdrReleaseMode::Linear,
        ..Default::default()
    };
    buses[0].hdr = Some(window);
    let config = AudioMixerSettings {
        master: crate::config::AudioMasterConfig {
            hdr: Some(window),
            ..Default::default()
        },
        bus_bindings: every_binding(),
        buses,
        retired_buses: vec![AudioRetiredBusConfig {
            id: 3,
            name: Some("Old".to_string()),
            replacement: Some("Music".to_string()),
        }],
        sends: vec![AudioSendConfig {
            source: "Stems".to_string(),
            target: "Music".to_string(),
            level: 0.5,
            tap: AudioSendTap::PreFader,
        }],
        vcas: vec![AudioVcaConfig {
            name: "Group".to_string(),
            volume_db: 0.0,
        }],
        concurrency: vec![crate::config::ConcurrencyGroupConfig {
            name: "Steps".to_string(),
            settings: crate::AudioConcurrencySettings::default(),
        }],
        ..Default::default()
    };
    let table = config.to_value_table().unwrap();
    for field in section().fields {
        let stored = table
            .get(&field.key)
            .unwrap_or_else(|| panic!("the mixer stores no {}", field.key));
        assert_declared(&field, stored, &field.key);
    }
}

#[test]
fn an_optional_field_says_so_with_empty_variants_and_keeps_the_rest() {
    let field = optional(text("vca", "VCA"));
    assert_eq!(field.variants, Some(Vec::new()));
    assert_eq!((field.key.as_str(), field.label.as_str()), ("vca", "VCA"));
    assert!(matches!(field.field_type, SettingsFieldType::String));
}
