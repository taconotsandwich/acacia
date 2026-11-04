use acacia_app::AuthoringSettingsProvider;
use acacia_binary::Value;

use super::*;
use crate::DspEffectConfig;
use crate::config::{
    AudioConfig, BusConfig, RetiredBusConfig, SendConfig, SendTap, SidechainConfig, VcaConfig,
};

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
    let every_effect = DspEffectKind::ALL
        .into_iter()
        .filter_map(|kind| toml::from_str(&format!("type = \"{}\"\nir = \"x\"", kind.name())).ok())
        .chain([toml::from_str("type = \"MultibandDynamics\"\n[top_band]\n").unwrap()])
        .collect::<Vec<DspEffectConfig>>();
    assert!(every_effect.len() >= 25, "{}", every_effect.len());
    let mut buses = vec![
        BusConfig {
            name: "Music".to_string(),
            id: Some(1),
            vca: Some("Group".to_string()),
            sidechain: Some(SidechainConfig {
                key_bus: "Stems".to_string(),
                ..Default::default()
            }),
            ..Default::default()
        },
        BusConfig {
            name: "Stems".to_string(),
            id: Some(2),
            parent: Some("Music".to_string()),
            ..Default::default()
        },
    ];
    // A bus runs at most eight effects.
    buses.extend(
        every_effect
            .chunks(8)
            .enumerate()
            .map(|(index, chain)| BusConfig {
                name: format!("Rack {index}"),
                id: Some(4 + index as u32),
                effects: chain.to_vec(),
                ..Default::default()
            }),
    );
    let config = AudioConfig {
        master: Default::default(),
        buses,
        retired_buses: vec![RetiredBusConfig {
            id: 3,
            name: Some("Old".to_string()),
            replacement: Some("Music".to_string()),
        }],
        sends: vec![SendConfig {
            source: "Stems".to_string(),
            target: "Music".to_string(),
            level: 0.5,
            tap: SendTap::PreFader,
        }],
        vcas: vec![VcaConfig {
            name: "Group".to_string(),
            volume_db: 0.0,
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
