use acacia_app::{
    SettingsError, SettingsFieldDef, SettingsFieldType, SettingsProvider, SettingsSchema,
    SettingsSection,
};
use acacia_ecs::Resource;
use serde::{Deserialize, Serialize};

/// Convert decibels to linear gain. 0 dB = 1.0, -inf dB = 0.0.
pub fn db_to_linear(db: f32) -> f32 {
    if db <= -80.0 {
        0.0
    } else {
        10.0_f32.powf(db / 20.0)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BusConfig {
    pub name: String,
    pub volume_db: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioConfig {
    pub sample_rate: u32,
    pub buffer_size: u32,
    pub physical_voices: u32,
    pub virtual_voices: u32,
    pub speed_of_sound: f32,
    pub buses: Vec<BusConfig>,
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            sample_rate: 48000,
            buffer_size: 512,
            physical_voices: 64,
            virtual_voices: 512,
            speed_of_sound: 343.0,
            buses: vec![
                BusConfig {
                    name: "Music".into(),
                    volume_db: 0.0,
                },
                BusConfig {
                    name: "SFX".into(),
                    volume_db: 0.0,
                },
                BusConfig {
                    name: "Voice".into(),
                    volume_db: 0.0,
                },
                BusConfig {
                    name: "UI".into(),
                    volume_db: 0.0,
                },
            ],
        }
    }
}

impl Resource for AudioConfig {}

impl SettingsProvider for AudioConfig {
    const KEY: &'static str = "audio_mixer";
    const DISPLAY_NAME: &'static str = "Audio Mixer";

    fn from_toml_table(table: &toml::Table) -> Result<Self, SettingsError> {
        let defaults = Self::default();
        Ok(Self {
            sample_rate: table
                .get("sample_rate")
                .and_then(|v| v.as_integer())
                .unwrap_or(defaults.sample_rate as i64) as u32,
            buffer_size: table
                .get("buffer_size")
                .and_then(|v| v.as_integer())
                .unwrap_or(defaults.buffer_size as i64) as u32,
            physical_voices: table
                .get("physical_voices")
                .and_then(|v| v.as_integer())
                .unwrap_or(defaults.physical_voices as i64) as u32,
            virtual_voices: table
                .get("virtual_voices")
                .and_then(|v| v.as_integer())
                .unwrap_or(defaults.virtual_voices as i64) as u32,
            speed_of_sound: table
                .get("speed_of_sound")
                .and_then(|v| v.as_float())
                .unwrap_or(defaults.speed_of_sound as f64) as f32,
            buses: defaults.buses,
        })
    }

    fn to_toml_table(&self) -> Result<toml::Table, SettingsError> {
        let mut table = toml::Table::new();
        table.insert(
            "sample_rate".to_string(),
            toml::Value::Integer(self.sample_rate as i64),
        );
        table.insert(
            "buffer_size".to_string(),
            toml::Value::Integer(self.buffer_size as i64),
        );
        table.insert(
            "physical_voices".to_string(),
            toml::Value::Integer(self.physical_voices as i64),
        );
        table.insert(
            "virtual_voices".to_string(),
            toml::Value::Integer(self.virtual_voices as i64),
        );
        table.insert(
            "speed_of_sound".to_string(),
            toml::Value::Float(self.speed_of_sound as f64),
        );
        Ok(table)
    }

    fn has_companion() -> bool {
        true
    }

    fn schema() -> SettingsSchema {
        SettingsSchema {
            sections: vec![
                SettingsSection {
                    title: "Output".to_string(),
                    fields: vec![
                        SettingsFieldDef {
                            key: "sample_rate".to_string(),
                            label: "Sample Rate".to_string(),
                            field_type: SettingsFieldType::Int,
                            tooltip: Some("Audio output sample rate in Hz".to_string()),
                            range: None,
                            variants: None,
                        },
                        SettingsFieldDef {
                            key: "buffer_size".to_string(),
                            label: "Buffer Size".to_string(),
                            field_type: SettingsFieldType::Int,
                            tooltip: Some(
                                "Requested audio callback size in frames; the device may clamp it"
                                    .to_string(),
                            ),
                            range: None,
                            variants: None,
                        },
                    ],
                },
                SettingsSection {
                    title: "Voices".to_string(),
                    fields: vec![
                        SettingsFieldDef {
                            key: "physical_voices".to_string(),
                            label: "Physical Voices".to_string(),
                            field_type: SettingsFieldType::Int,
                            tooltip: Some("Maximum simultaneously audible voices".to_string()),
                            range: None,
                            variants: None,
                        },
                        SettingsFieldDef {
                            key: "virtual_voices".to_string(),
                            label: "Virtual Voices".to_string(),
                            field_type: SettingsFieldType::Int,
                            tooltip: Some("Maximum tracked virtual voices".to_string()),
                            range: None,
                            variants: None,
                        },
                        SettingsFieldDef {
                            key: "speed_of_sound".to_string(),
                            label: "Speed of Sound".to_string(),
                            field_type: SettingsFieldType::Float,
                            tooltip: Some("Speed of sound in m/s for 3D audio".to_string()),
                            range: None,
                            variants: None,
                        },
                    ],
                },
            ],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_sample_rate_is_48000() {
        let config = AudioConfig::default();
        assert_eq!(config.sample_rate, 48000);
    }

    #[test]
    fn default_has_four_buses() {
        let config = AudioConfig::default();
        assert_eq!(config.buses.len(), 4);
    }

    #[test]
    fn default_bus_names() {
        let config = AudioConfig::default();
        assert_eq!(config.buses[0].name, "Music");
        assert_eq!(config.buses[1].name, "SFX");
        assert_eq!(config.buses[2].name, "Voice");
        assert_eq!(config.buses[3].name, "UI");
    }

    #[test]
    fn default_speed_of_sound_is_343() {
        let config = AudioConfig::default();
        assert!((config.speed_of_sound - 343.0).abs() < f32::EPSILON);
    }

    #[test]
    fn default_voice_counts() {
        let config = AudioConfig::default();
        assert_eq!(config.physical_voices, 64);
        assert_eq!(config.virtual_voices, 512);
    }

    #[test]
    fn serde_round_trip() {
        let config = AudioConfig {
            sample_rate: 44100,
            buffer_size: 256,
            physical_voices: 32,
            virtual_voices: 256,
            speed_of_sound: 340.0,
            buses: vec![BusConfig {
                name: "Master".into(),
                volume_db: -3.0,
            }],
        };
        let json = serde_json::to_string(&config).unwrap();
        let deserialized: AudioConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(config, deserialized);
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
}
