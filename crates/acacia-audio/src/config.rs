use std::collections::HashSet;

#[cfg(any(feature = "authoring", test))]
use acacia_app::{
    AuthoringSettingsProvider, SettingsFieldDef, SettingsFieldType, SettingsSchema, SettingsSection,
};
use acacia_app::{PreparedSettingsApply, SettingsError, SettingsProvider};
use acacia_binary::Table;
#[cfg(any(feature = "authoring", test))]
use acacia_binary::Value;
use acacia_ecs::Resource;
use serde::Deserialize;
#[cfg(any(feature = "authoring", test))]
use serde::Serialize;

/// Convert decibels to linear gain. 0 dB = 1.0, -inf dB = 0.0.
pub fn db_to_linear(db: f32) -> f32 {
    if db <= -80.0 {
        0.0
    } else {
        10.0_f32.powf(db / 20.0)
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
pub struct BusConfig {
    pub name: String,
    pub volume_db: f32,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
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

fn unsigned_field(table: &Table, key: &str, default: u32) -> Result<u32, SettingsError> {
    let Some(value) = table.get(key) else {
        return Ok(default);
    };
    let raw = value
        .as_integer()
        .ok_or_else(|| SettingsError::InvalidValue {
            field: key.to_string(),
            message: "expected an integer".to_string(),
        })?;
    u32::try_from(raw).map_err(|_| SettingsError::InvalidValue {
        field: key.to_string(),
        message: format!("{raw} is outside the u32 range"),
    })
}

fn float_field(table: &Table, key: &str, default: f32) -> Result<f32, SettingsError> {
    let Some(value) = table.get(key) else {
        return Ok(default);
    };
    let raw = value
        .as_float()
        .ok_or_else(|| SettingsError::InvalidValue {
            field: key.to_string(),
            message: "expected a float".to_string(),
        })?;
    let converted = raw as f32;
    if !converted.is_finite() {
        return Err(SettingsError::InvalidValue {
            field: key.to_string(),
            message: format!("{raw} is outside the finite f32 range"),
        });
    }
    Ok(converted)
}

impl AudioConfig {
    fn validate(&self) -> Result<(), SettingsError> {
        for (field, value) in [
            ("sample_rate", self.sample_rate),
            ("buffer_size", self.buffer_size),
            ("physical_voices", self.physical_voices),
            ("virtual_voices", self.virtual_voices),
        ] {
            if value == 0 {
                return Err(SettingsError::InvalidValue {
                    field: field.to_string(),
                    message: "must be greater than zero".to_string(),
                });
            }
        }
        let buffer_size =
            usize::try_from(self.buffer_size).map_err(|_| SettingsError::InvalidValue {
                field: "buffer_size".to_string(),
                message: format!("{} is outside the usize range", self.buffer_size),
            })?;
        if buffer_size.checked_mul(2).is_none() {
            return Err(SettingsError::InvalidValue {
                field: "buffer_size".to_string(),
                message: "is too large for a stereo sample buffer".to_string(),
            });
        }
        if self.virtual_voices < self.physical_voices {
            return Err(SettingsError::InvalidValue {
                field: "virtual_voices".to_string(),
                message: "must be greater than or equal to physical_voices".to_string(),
            });
        }
        if !self.speed_of_sound.is_finite() || self.speed_of_sound <= 0.0 {
            return Err(SettingsError::InvalidValue {
                field: "speed_of_sound".to_string(),
                message: "must be finite and greater than zero".to_string(),
            });
        }
        let mut names = HashSet::with_capacity(self.buses.len());
        for (index, bus) in self.buses.iter().enumerate() {
            if bus.name.trim().is_empty() {
                return Err(SettingsError::InvalidValue {
                    field: format!("buses[{index}].name"),
                    message: "cannot be empty".to_string(),
                });
            }
            if bus.name == "Master" {
                return Err(SettingsError::InvalidValue {
                    field: format!("buses[{index}].name"),
                    message: "Master is reserved for the root mixer bus".to_string(),
                });
            }
            if !names.insert(bus.name.as_str()) {
                return Err(SettingsError::InvalidValue {
                    field: format!("buses[{index}].name"),
                    message: format!("duplicate bus name '{}'", bus.name),
                });
            }
            if !bus.volume_db.is_finite() {
                return Err(SettingsError::InvalidValue {
                    field: format!("buses[{index}].volume_db"),
                    message: "must be finite".to_string(),
                });
            }
        }
        Ok(())
    }
}

impl Resource for AudioConfig {}

impl SettingsProvider for AudioConfig {
    const KEY: &'static str = "audio_mixer";

    fn from_value_table(table: &Table) -> Result<Self, SettingsError> {
        let defaults = Self::default();
        let buses = match table.get("buses") {
            None => defaults.buses,
            Some(value) => {
                acacia_binary::from_value::<Vec<BusConfig>>(value.clone()).map_err(|error| {
                    SettingsError::InvalidValue {
                        field: "buses".to_string(),
                        message: error.to_string(),
                    }
                })?
            }
        };
        let config = Self {
            sample_rate: unsigned_field(table, "sample_rate", defaults.sample_rate)?,
            buffer_size: unsigned_field(table, "buffer_size", defaults.buffer_size)?,
            physical_voices: unsigned_field(table, "physical_voices", defaults.physical_voices)?,
            virtual_voices: unsigned_field(table, "virtual_voices", defaults.virtual_voices)?,
            speed_of_sound: float_field(table, "speed_of_sound", defaults.speed_of_sound)?,
            buses,
        };
        config.validate()?;
        Ok(config)
    }

    fn prepare_apply(
        self,
        _world: &acacia_ecs::World,
    ) -> Result<PreparedSettingsApply, SettingsError> {
        self.validate()?;
        Ok(Box::new(move |world| {
            world.insert_resource(self);
        }))
    }
}

#[cfg(any(feature = "authoring", test))]
impl AuthoringSettingsProvider for AudioConfig {
    const DISPLAY_NAME: &'static str = "Audio Mixer";

    fn to_value_table(&self) -> Result<Table, SettingsError> {
        self.validate()?;
        let mut table = Table::new();
        table.insert(
            "sample_rate".to_string(),
            Value::Integer(self.sample_rate as i64),
        );
        table.insert(
            "buffer_size".to_string(),
            Value::Integer(self.buffer_size as i64),
        );
        table.insert(
            "physical_voices".to_string(),
            Value::Integer(self.physical_voices as i64),
        );
        table.insert(
            "virtual_voices".to_string(),
            Value::Integer(self.virtual_voices as i64),
        );
        table.insert(
            "speed_of_sound".to_string(),
            Value::Float(self.speed_of_sound as f64),
        );
        table.insert("buses".to_string(), acacia_binary::to_value(&self.buses)?);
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
    fn settings_reject_invalid_types_ranges_and_unsigned_overflow() {
        let mut wrong_type = Table::new();
        wrong_type.insert(
            "sample_rate".to_string(),
            Value::String("48000".to_string()),
        );
        assert!(AudioConfig::from_value_table(&wrong_type).is_err());

        let mut negative = Table::new();
        negative.insert("buffer_size".to_string(), Value::Integer(-1));
        assert!(AudioConfig::from_value_table(&negative).is_err());

        let mut overflow = Table::new();
        overflow.insert(
            "physical_voices".to_string(),
            Value::Integer(i64::from(u32::MAX) + 1),
        );
        assert!(AudioConfig::from_value_table(&overflow).is_err());

        let mut zero = Table::new();
        zero.insert("sample_rate".to_string(), Value::Integer(0));
        assert!(AudioConfig::from_value_table(&zero).is_err());

        let mut reversed_voice_limits = Table::new();
        reversed_voice_limits.insert("physical_voices".to_string(), Value::Integer(64));
        reversed_voice_limits.insert("virtual_voices".to_string(), Value::Integer(32));
        assert!(AudioConfig::from_value_table(&reversed_voice_limits).is_err());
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

        let config = AudioConfig::from_value_table(&table).unwrap();

        assert_eq!(
            config.buses,
            vec![BusConfig {
                name: "Ambience".to_string(),
                volume_db: -2.5,
            }]
        );

        let serialized = config.to_value_table().unwrap();
        let restored = AudioConfig::from_value_table(&serialized).unwrap();
        assert_eq!(restored.buses, config.buses);
    }

    #[test]
    fn programmatic_invalid_config_is_rejected_before_world_mutation() {
        let invalid = AudioConfig {
            sample_rate: 0,
            ..AudioConfig::default()
        };
        let original = AudioConfig::default();
        let mut world = acacia_ecs::World::new();
        world.insert_resource(original.clone());

        assert!(invalid.prepare_apply(&world).is_err());
        assert_eq!(world.resource::<AudioConfig>(), &original);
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
