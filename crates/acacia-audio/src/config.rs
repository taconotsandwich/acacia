use std::collections::HashSet;

#[cfg(any(feature = "authoring", test))]
use acacia_app::{
    AuthoringSettingsProvider, SettingsFieldDef, SettingsFieldType, SettingsSchema, SettingsSection,
};
use acacia_app::{PreparedSettingsApply, SettingsError, SettingsProvider};
use acacia_binary::{Table, Value};
use acacia_ecs::Resource;
use serde::Serialize;
use serde::de::{DeserializeOwned, Error as _};
use serde::{Deserialize, Deserializer};

/// Convert decibels to linear gain. 0 dB = 1.0, -inf dB = 0.0.
pub fn db_to_linear(db: f32) -> f32 {
    if db <= -80.0 {
        0.0
    } else {
        10.0_f32.powf(db / 20.0)
    }
}

mod mixer;
#[cfg(any(feature = "authoring", test))]
mod mixer_schema;
mod output;
mod table;
pub use mixer::{
    BusConfig, MasterConfig, RetiredBusConfig, SendConfig, SendTap, SidechainConfig, VcaConfig,
};
use table::AudioConfigTable;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioConfig {
    pub sample_rate: u32,
    #[serde(default)]
    pub mix_layout: Option<crate::SpeakerLayout>,
    pub buffer_size: u32,
    pub physical_voices: u32,
    pub virtual_voices: u32,
    pub command_queue_capacity: usize,
    pub stream_ring_ms: u32,
    #[serde(default = "crate::stream::buffers::default_decode_frames")]
    pub stream_decode_frames: u32,
    /// Maximum bytes per filesystem read for encoded playback streams.
    pub stream_read_chunk_bytes: u32,
    #[serde(default = "crate::stream::buffers::default_refill_percent")]
    pub stream_refill_percent: u32,
    #[serde(default = "crate::stream::buffers::default_prebuffer_percent")]
    pub stream_prebuffer_percent: u32,
    pub max_stream_voices: u32,
    pub speed_of_sound: f32,
    #[serde(default)]
    pub spatializer: crate::spatial::hrtf::Spatializer,
    pub buses: Vec<BusConfig>,
    /// Ids of removed buses, which a bus without an explicit id skips.
    #[serde(default)]
    pub retired_buses: Vec<RetiredBusConfig>,
    #[serde(default)]
    pub master: MasterConfig,
    #[serde(default)]
    pub sends: Vec<SendConfig>,
    #[serde(default)]
    pub vcas: Vec<VcaConfig>,
    /// The game parameters that drive bus state, and the bus levels that feed
    /// parameters. Loaded into the event system, not the graph.
    #[serde(default)]
    pub bus_bindings: crate::AudioBusBindings,
    /// The `AudioDeviceInfo::id` of the output to open; `None` opens the
    /// selected backend's default. Browser selection requires `setSinkId` support.
    #[serde(default)]
    pub output_device: Option<String>,
    /// Explicit output host. Otherwise inferred from the device id or platform default.
    #[serde(default)]
    pub output_backend: Option<crate::AudioBackend>,
    /// Optional backend to try after the selected output and its host default fail.
    /// None keeps startup and recovery on the selected backend.
    #[serde(default)]
    pub output_fallback_backend: Option<crate::AudioBackend>,
    #[serde(default)]
    pub output_mode: crate::AudioOutputMode,
    /// Rows the audio editor authors, which the engine checks and loading does not.
    #[serde(default)]
    pub secondary_outputs: Vec<SecondaryOutputRow>,
    #[serde(default)]
    pub ambisonic_order: crate::AmbisonicOrder,
    /// A list, as the settings route takes elements out and not records.
    #[serde(default)]
    pub audio_objects: Vec<crate::AudioObjectConfig>,
    #[serde(default)]
    pub haptic_buses: Vec<HapticBusRow>,
}

/// A secondary output as the editor writes it: a blank device or backend means
/// the default one, as an edit cannot take a key out of a row.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SecondaryOutputRow {
    pub name: String,
    pub bus: String,
    pub device: String,
    pub backend: String,
    pub volume_db: f32,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HapticBusRow {
    pub bus: String,
    pub device: u32,
    pub low_gain: f32,
    pub high_gain: f32,
    pub envelope: crate::EnvelopeOptions,
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            sample_rate: 48000,
            mix_layout: None,
            buffer_size: 512,
            physical_voices: 64,
            virtual_voices: 512,
            command_queue_capacity: 4096,
            stream_ring_ms: 1500,
            stream_decode_frames: crate::stream::buffers::default_decode_frames(),
            stream_read_chunk_bytes: crate::stream::buffers::default_read_chunk_bytes(),
            stream_refill_percent: crate::stream::buffers::default_refill_percent(),
            stream_prebuffer_percent: crate::stream::buffers::default_prebuffer_percent(),
            max_stream_voices: 16,
            speed_of_sound: 343.0,
            spatializer: Default::default(),
            retired_buses: Vec::new(),
            master: MasterConfig::default(),
            sends: Vec::new(),
            vcas: Vec::new(),
            bus_bindings: Default::default(),
            output_device: None,
            output_backend: None,
            output_fallback_backend: None,
            output_mode: crate::AudioOutputMode::Realtime,
            secondary_outputs: Vec::new(),
            ambisonic_order: Default::default(),
            audio_objects: Vec::new(),
            haptic_buses: Vec::new(),
            buses: vec![
                BusConfig {
                    name: "Music".into(),
                    volume_db: 0.0,
                    ..BusConfig::default()
                },
                BusConfig {
                    name: "SFX".into(),
                    volume_db: 0.0,
                    ..BusConfig::default()
                },
                BusConfig {
                    name: "Voice".into(),
                    volume_db: 0.0,
                    ..BusConfig::default()
                },
                BusConfig {
                    name: "UI".into(),
                    volume_db: 0.0,
                    ..BusConfig::default()
                },
            ],
        }
    }
}

fn deserialize_finite_float<'de, D>(deserializer: D) -> Result<f32, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Value::deserialize(deserializer)?;
    let Value::Float(raw) = value else {
        return Err(D::Error::custom("expected a float"));
    };
    let converted = raw as f32;
    if converted.is_finite() {
        Ok(converted)
    } else {
        Err(D::Error::custom(format!(
            "{raw} is outside the finite f32 range"
        )))
    }
}

/// The editor writes an empty string for a cleared field; it means the
/// host default, as an absent field does.
fn deserialize_device_id<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let device = Option::<String>::deserialize(deserializer)?;
    Ok(device.filter(|id| !id.trim().is_empty()))
}

fn output_row<T: DeserializeOwned + Default>(table: &Table, key: &str) -> Result<T, SettingsError> {
    table.get(key).map_or(Ok(T::default()), |value| {
        acacia_binary::from_value(value.clone()).map_err(|error| SettingsError::InvalidValue {
            field: key.to_string(),
            message: error.to_string(),
        })
    })
}

/// A row at its default stays out of the table, as it does out of the file.
#[cfg(any(feature = "authoring", test))]
fn insert_output_row<T: Serialize + Default + PartialEq>(
    table: &mut Table,
    key: &str,
    row: &T,
) -> Result<(), SettingsError> {
    if *row != T::default() {
        table.insert(key.to_string(), acacia_binary::to_value(row)?);
    }
    Ok(())
}

impl AudioConfig {
    pub(crate) fn resolved_mix_layout(&self, default_channels: usize) -> crate::SpeakerLayout {
        self.mix_layout.clone().unwrap_or_else(|| {
            crate::SpeakerLayout::for_channels(
                default_channels.clamp(1, crate::MAX_AUDIO_CHANNELS) as u16
            )
            .expect("bounded mixer channels")
        })
    }

    pub(crate) fn validate(&self) -> Result<(), SettingsError> {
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
        if buffer_size.checked_mul(crate::MAX_AUDIO_CHANNELS).is_none() {
            return Err(SettingsError::InvalidValue {
                field: "buffer_size".to_string(),
                message: "is too large for the maximum mixer channel count".to_string(),
            });
        }
        if self.virtual_voices < self.physical_voices {
            return Err(SettingsError::InvalidValue {
                field: "virtual_voices".to_string(),
                message: "must be greater than or equal to physical_voices".to_string(),
            });
        }
        crate::StreamBufferOptions {
            ring_ms: self.stream_ring_ms,
            decode_frames: self.stream_decode_frames,
            read_chunk_bytes: self.stream_read_chunk_bytes,
            refill_percent: self.stream_refill_percent,
            prebuffer_percent: self.stream_prebuffer_percent,
        }
        .validate()
        .map_err(|error| SettingsError::InvalidValue {
            field: "stream_buffers".into(),
            message: error.to_string(),
        })?;
        for (field, value, maximum) in [
            ("max_stream_voices", self.max_stream_voices, 256),
            ("physical_voices", self.physical_voices, 256),
            ("virtual_voices", self.virtual_voices, 4096),
        ] {
            if value == 0 || value > maximum {
                return Err(SettingsError::InvalidValue {
                    field: field.into(),
                    message: format!("must be in the range 1..={maximum}"),
                });
            }
        }
        if self.command_queue_capacity == 0 {
            return Err(SettingsError::InvalidValue {
                field: "command_queue_capacity".to_string(),
                message: "must be greater than zero".to_string(),
            });
        }
        if !self.speed_of_sound.is_finite() || self.speed_of_sound <= 0.0 {
            return Err(SettingsError::InvalidValue {
                field: "speed_of_sound".to_string(),
                message: "must be finite and greater than zero".to_string(),
            });
        }
        if !cfg!(feature = "hrtf") && self.spatializer == crate::spatial::hrtf::Spatializer::Hrtf {
            return Err(SettingsError::InvalidValue {
                field: "spatializer".into(),
                message: "Hrtf requires the audio_hrtf build feature".into(),
            });
        }
        if self.spatializer == crate::spatial::hrtf::Spatializer::Hrtf
            && !(8_000..=192_000).contains(&self.sample_rate)
        {
            return Err(SettingsError::InvalidValue {
                field: "sample_rate".into(),
                message: "Hrtf requires a sample rate between 8 and 192 kHz".into(),
            });
        }
        if self
            .output_device
            .as_deref()
            .is_some_and(|id| id.trim().is_empty())
        {
            return Err(SettingsError::InvalidValue {
                field: "output_device".into(),
                message: "must name a device or be absent".into(),
            });
        }
        if let Some(backend) = self.output_backend {
            backend
                .validate_device(self.output_device.as_deref())
                .map_err(|error| SettingsError::InvalidValue {
                    field: "output_backend".into(),
                    message: error.to_string(),
                })?;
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
            validate_hdr(&bus.hdr, || format!("buses[{index}].hdr"))?;
        }
        validate_hdr(&self.master.hdr, || "master.hdr".to_string())?;
        self.bus_bindings
            .validate()
            .map_err(|error| SettingsError::InvalidValue {
                field: "bus_bindings".into(),
                message: error.to_string(),
            })?;
        let mut retired = HashSet::with_capacity(self.retired_buses.len());
        for (index, bus) in self.retired_buses.iter().enumerate() {
            let invalid = |message: &str| SettingsError::InvalidValue {
                field: format!("retired_buses[{index}].id"),
                message: message.to_string(),
            };
            if bus.id == 0 {
                return Err(invalid("the Master bus id cannot be retired"));
            }
            if !retired.insert(bus.id) {
                return Err(invalid("retired more than once"));
            }
            if self.buses.iter().any(|active| active.id == Some(bus.id)) {
                return Err(invalid("still used by an active bus"));
            }
        }
        crate::mixer::topology::GraphLayout::with_config(self, |_| Ok(())).map_err(|error| {
            SettingsError::InvalidValue {
                field: "buses".into(),
                message: error.to_string(),
            }
        })?;
        Ok(())
    }
}

fn validate_hdr(
    window: &Option<crate::HdrConfig>,
    field: impl FnOnce() -> String,
) -> Result<(), SettingsError> {
    window
        .as_ref()
        .map_or(Ok(()), crate::HdrConfig::validate)
        .map_err(|error| SettingsError::InvalidValue {
            field: field(),
            message: error.to_string(),
        })
}

impl Resource for AudioConfig {}

impl SettingsProvider for AudioConfig {
    const KEY: &'static str = "audio_mixer";

    fn from_value_table(table: &Table) -> Result<Self, SettingsError> {
        let mut config = acacia_binary::from_value::<AudioConfigTable>(Value::Table(table.clone()))
            .map(Self::from)
            .map_err(|error| SettingsError::InvalidValue {
                field: Self::KEY.to_string(),
                message: error.to_string(),
            })?;
        config.secondary_outputs = output_row(table, "secondary_outputs")?;
        config.ambisonic_order = output_row(table, "ambisonic_order")?;
        config.audio_objects = output_row(table, "audio_objects")?;
        config.haptic_buses = output_row(table, "haptic_buses")?;
        config.validate()?;
        Ok(config)
    }

    fn prepare_apply(
        self,
        _world: &acacia_ecs::World,
    ) -> Result<PreparedSettingsApply, SettingsError> {
        self.validate()?;
        Ok(Box::new(move |world| {
            crate::plugin::apply_mixer_settings(world, &self);
            world.insert_resource(self);
        }))
    }
}

#[cfg(any(feature = "authoring", test))]
impl AuthoringSettingsProvider for AudioConfig {
    const DISPLAY_NAME: &'static str = "Audio Mixer";

    fn to_value_table(&self) -> Result<Table, SettingsError> {
        self.validate()?;
        let Value::Table(mut table) = acacia_binary::to_value(AudioConfigTable::from(self))? else {
            unreachable!("a serialized config struct is always a table")
        };
        insert_output_row(&mut table, "secondary_outputs", &self.secondary_outputs)?;
        insert_output_row(&mut table, "ambisonic_order", &self.ambisonic_order)?;
        insert_output_row(&mut table, "audio_objects", &self.audio_objects)?;
        insert_output_row(&mut table, "haptic_buses", &self.haptic_buses)?;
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
                            tooltip: Some(
                                "Audio output sample rate in Hz; takes effect when the output restarts"
                                    .to_string(),
                            ),
                            range: None,
                            variants: None,
                        },
                        SettingsFieldDef {
                            key: "buffer_size".to_string(),
                            label: "Buffer Size".to_string(),
                            field_type: SettingsFieldType::Int,
                            tooltip: Some(
                                "Requested audio callback size in frames; the device may clamp it; takes effect when the output restarts"
                                    .to_string(),
                            ),
                            range: None,
                            variants: None,
                        },
                        SettingsFieldDef {
                            key: "command_queue_capacity".to_string(),
                            label: "Command Queue Capacity".to_string(),
                            field_type: SettingsFieldType::Int,
                            tooltip: Some(
                                "Maximum pending game-thread audio commands; takes effect when the output restarts"
                                    .to_string(),
                            ),
                            range: None,
                            variants: None,
                        },
                        SettingsFieldDef {
                            key: "output_device".to_string(),
                            label: "Output Device".to_string(),
                            field_type: SettingsFieldType::String,
                            tooltip: Some(
                                "Device id from the audio device list; empty for the host default"
                                    .to_string(),
                            ),
                            range: None,
                            variants: None,
                        },
                        SettingsFieldDef {
                            key: "output_backend".into(),
                            label: "Output Backend".into(),
                            field_type: SettingsFieldType::Enum,
                            tooltip: Some("Output host; absent selects the device backend or platform default".into()),
                            range: None,
                            variants: Some(crate::AudioBackend::ALL.iter().map(|backend| backend.id().into()).collect()),
                        },
                        SettingsFieldDef {
                            key: "output_fallback_backend".into(),
                            label: "Fallback Output Backend".into(),
                            field_type: SettingsFieldType::Enum,
                            tooltip: Some("Optional backend used when the selected output cannot open or recover".into()),
                            range: None,
                            variants: Some(crate::AudioBackend::ALL.iter().map(|backend| backend.id().into()).collect()),
                        },
                        SettingsFieldDef {
                            key: "output_mode".into(),
                            label: "Output Mode".into(),
                            field_type: SettingsFieldType::Enum,
                            tooltip: Some("Realtime device playback or application-driven manual rendering".into()),
                            range: None,
                            variants: Some(vec!["realtime".into(), "manual".into()]),
                        },
                    ],
                },
                SettingsSection {
                    title: "Voices".to_string(),
                    fields: vec![
                        SettingsFieldDef {
                            key: "stream_ring_ms".into(),
                            label: "Stream Buffer (ms)".into(),
                            field_type: SettingsFieldType::Int,
                            tooltip: Some("Per-stream PCM buffering budget in milliseconds".into()),
                            range: None,
                            variants: None,
                        },
                        SettingsFieldDef {
                            key: "max_stream_voices".into(),
                            label: "Streaming Voices".into(),
                            field_type: SettingsFieldType::Int,
                            tooltip: Some("Maximum simultaneous clip streams".into()),
                            range: None,
                            variants: None,
                        },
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
                        SettingsFieldDef {
                            key: "spatializer".into(),
                            label: "Spatial Renderer".into(),
                            field_type: SettingsFieldType::Enum,
                            tooltip: Some(
                                "Hrtf uses measured MIT KEMAR responses for headphones".into(),
                            ),
                            range: None,
                            variants: Some(if cfg!(feature = "hrtf") {
                                vec!["Panning".into(), "Hrtf".into()]
                            } else {
                                vec!["Panning".into()]
                            }),
                        },
                    ],
                },
                output_rows_section(),
                mixer_schema::section(),
            ],
        }
    }
}

/// What the settings route lets an edit write of the editor's rows.
#[cfg(any(feature = "authoring", test))]
fn output_rows_section() -> SettingsSection {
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
    backends.extend(crate::AudioBackend::ALL.map(|backend| backend.id()));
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
        choice("fallback", "Fallback", &["Panning", "Hrtf"]),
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

#[cfg(test)]
#[path = "tests/config/mod.rs"]
mod tests;
