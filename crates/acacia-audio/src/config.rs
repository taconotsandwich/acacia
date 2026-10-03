use std::collections::HashSet;

#[cfg(any(feature = "authoring", test))]
use acacia_app::{
    AuthoringSettingsProvider, SettingsFieldDef, SettingsFieldType, SettingsSchema, SettingsSection,
};
use acacia_app::{PreparedSettingsApply, SettingsError, SettingsProvider};
use acacia_binary::{Table, Value};
use acacia_ecs::Resource;
use serde::Serialize;
use serde::de::Error as _;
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
pub use mixer::{BusConfig, MasterConfig, SendConfig, SendTap, SidechainConfig, VcaConfig};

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
    pub max_stream_voices: u32,
    pub speed_of_sound: f32,
    #[serde(default)]
    pub spatializer: crate::spatial::hrtf::Spatializer,
    pub buses: Vec<BusConfig>,
    #[serde(default)]
    pub master: MasterConfig,
    #[serde(default)]
    pub sends: Vec<SendConfig>,
    #[serde(default)]
    pub vcas: Vec<VcaConfig>,
    /// The `AudioDeviceInfo::id` of the output to open; `None` opens the
    /// selected backend's default. Browser selection requires `setSinkId` support.
    #[serde(default)]
    pub output_device: Option<String>,
    /// Explicit output host. Otherwise inferred from the device id or platform default.
    #[serde(default)]
    pub output_backend: Option<crate::AudioBackend>,
    #[serde(default)]
    pub output_mode: crate::AudioOutputMode,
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
            max_stream_voices: 16,
            speed_of_sound: 343.0,
            spatializer: Default::default(),
            master: MasterConfig::default(),
            sends: Vec::new(),
            vcas: Vec::new(),
            output_device: None,
            output_backend: None,
            output_mode: crate::AudioOutputMode::Realtime,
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

#[derive(Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
#[serde(default)]
struct AudioConfigTable {
    sample_rate: u32,
    mix_layout: Option<crate::SpeakerLayout>,
    buffer_size: u32,
    physical_voices: u32,
    virtual_voices: u32,
    command_queue_capacity: usize,
    stream_ring_ms: u32,
    stream_decode_frames: u32,
    max_stream_voices: u32,
    #[serde(deserialize_with = "deserialize_finite_float")]
    speed_of_sound: f32,
    spatializer: crate::spatial::hrtf::Spatializer,
    buses: Vec<BusConfig>,
    master: MasterConfig,
    sends: Vec<SendConfig>,
    vcas: Vec<VcaConfig>,
    #[serde(deserialize_with = "deserialize_device_id")]
    output_device: Option<String>,
    output_backend: Option<crate::AudioBackend>,
    output_mode: crate::AudioOutputMode,
}

impl Default for AudioConfigTable {
    fn default() -> Self {
        let config = AudioConfig::default();
        Self {
            sample_rate: config.sample_rate,
            mix_layout: config.mix_layout.clone(),
            buffer_size: config.buffer_size,
            physical_voices: config.physical_voices,
            virtual_voices: config.virtual_voices,
            command_queue_capacity: config.command_queue_capacity,
            stream_ring_ms: config.stream_ring_ms,
            stream_decode_frames: config.stream_decode_frames,
            max_stream_voices: config.max_stream_voices,
            speed_of_sound: config.speed_of_sound,
            spatializer: config.spatializer,
            buses: config.buses,
            master: config.master,
            sends: config.sends,
            vcas: config.vcas,
            output_device: config.output_device,
            output_backend: config.output_backend,
            output_mode: config.output_mode,
        }
    }
}

impl From<AudioConfigTable> for AudioConfig {
    fn from(table: AudioConfigTable) -> Self {
        Self {
            sample_rate: table.sample_rate,
            mix_layout: table.mix_layout,
            buffer_size: table.buffer_size,
            physical_voices: table.physical_voices,
            virtual_voices: table.virtual_voices,
            command_queue_capacity: table.command_queue_capacity,
            stream_ring_ms: table.stream_ring_ms,
            stream_decode_frames: table.stream_decode_frames,
            max_stream_voices: table.max_stream_voices,
            speed_of_sound: table.speed_of_sound,
            spatializer: table.spatializer,
            buses: table.buses,
            master: table.master,
            sends: table.sends,
            vcas: table.vcas,
            output_device: table.output_device,
            output_backend: table.output_backend,
            output_mode: table.output_mode,
        }
    }
}

impl From<&AudioConfig> for AudioConfigTable {
    fn from(config: &AudioConfig) -> Self {
        Self {
            sample_rate: config.sample_rate,
            mix_layout: config.mix_layout.clone(),
            buffer_size: config.buffer_size,
            physical_voices: config.physical_voices,
            virtual_voices: config.virtual_voices,
            command_queue_capacity: config.command_queue_capacity,
            stream_ring_ms: config.stream_ring_ms,
            stream_decode_frames: config.stream_decode_frames,
            max_stream_voices: config.max_stream_voices,
            speed_of_sound: config.speed_of_sound,
            spatializer: config.spatializer,
            buses: config.buses.clone(),
            master: config.master.clone(),
            sends: config.sends.clone(),
            vcas: config.vcas.clone(),
            output_device: config.output_device.clone(),
            output_backend: config.output_backend,
            output_mode: config.output_mode,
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
        }
        crate::mixer::topology::GraphLayout::from_config(self).map_err(|error| {
            SettingsError::InvalidValue {
                field: "buses".into(),
                message: error.to_string(),
            }
        })?;
        Ok(())
    }
}

impl Resource for AudioConfig {}

impl SettingsProvider for AudioConfig {
    const KEY: &'static str = "audio_mixer";

    fn from_value_table(table: &Table) -> Result<Self, SettingsError> {
        let config = acacia_binary::from_value::<AudioConfigTable>(Value::Table(table.clone()))
            .map(Self::from)
            .map_err(|error| SettingsError::InvalidValue {
                field: Self::KEY.to_string(),
                message: error.to_string(),
            })?;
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
        let Value::Table(table) = acacia_binary::to_value(AudioConfigTable::from(self))? else {
            unreachable!("a serialized config struct is always a table")
        };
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
                        SettingsFieldDef {
                            key: "command_queue_capacity".to_string(),
                            label: "Command Queue Capacity".to_string(),
                            field_type: SettingsFieldType::Int,
                            tooltip: Some("Maximum pending game-thread audio commands".to_string()),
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
            ],
        }
    }
}

#[cfg(test)]
#[path = "tests/config/mod.rs"]
mod tests;
