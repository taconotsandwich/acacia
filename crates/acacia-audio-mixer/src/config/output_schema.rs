use acacia_app::{SettingsFieldDef, SettingsFieldType, SettingsSection};

/// What the settings route lets an edit write of the editor's rows.
pub(super) fn section() -> SettingsSection {
    use SettingsFieldType::{Enum, Float, Int, List, Record, String as Text};
    fn field(key: &str, label: &str, field_type: SettingsFieldType) -> SettingsFieldDef {
        SettingsFieldDef {
            key: key.to_string(),
            label: label.to_string(),
            field_type,
            tooltip: None,
            range: None,
            variants: None,
        }
    }
    fn choice(key: &str, label: &str, variants: &[&str]) -> SettingsFieldDef {
        SettingsFieldDef {
            variants: Some(variants.iter().map(|variant| variant.to_string()).collect()),
            ..field(key, label, Enum)
        }
    }
    fn records(key: &str, label: &str, fields: Vec<SettingsFieldDef>) -> SettingsFieldDef {
        let element = Box::new(field("element", label, Record { fields }));
        field(key, label, List { element })
    }
    let mut backends = vec![""];
    backends.extend(crate::AudioBackend::ALL.iter().copied().map(crate::engine::backend_id));
    let secondaries = vec![
        field("name", "Name", Text),
        field("bus", "Bus", Text),
        field("device", "Device", Text),
        choice("backend", "Backend", &backends),
        field("volume_db", "Volume (dB)", Float),
    ];
    let objects = vec![
        field("bus", "Bus", Text),
        field("max_objects", "Max Objects", Int),
        choice("fallback", "Fallback", &["panning", "hrtf"]),
    ];
    let envelope = vec![
        field("attack_ms", "Attack (ms)", Float),
        field("release_ms", "Release (ms)", Float),
        field("hop_size", "Hop Size", Int),
        choice("mode", "Mode", &["Peak", "Rms"]),
    ];
    let haptics = vec![
        field("bus", "Bus", Text),
        field("device", "Device", Int),
        field("low_gain", "Low Gain", Float),
        field("high_gain", "High Gain", Float),
        field("envelope", "Envelope", Record { fields: envelope }),
    ];
    SettingsSection {
        title: "Secondary Outputs and Haptics".to_string(),
        fields: vec![
            records("secondary_outputs", "Secondary Outputs", secondaries),
            SettingsFieldDef {
                range: Some(acacia_app::SettingsRange { min: 1.0, max: 5.0 }),
                ..field("ambisonic_order", "Ambisonic Order", Int)
            },
            records("audio_objects", "Audio Objects", objects),
            records("haptic_buses", "Haptic Buses", haptics),
        ],
    }
}
