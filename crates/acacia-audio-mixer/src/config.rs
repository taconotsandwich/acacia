use crate::backend::AudioBackendInternal;
use acacia_audio_core::engine::Validate;

use crate::mixer::topology::config::GraphLayoutInternal;

use std::collections::HashSet;

#[cfg(any(feature = "authoring", test, feature = "test-support"))]
use acacia_app::{AuthoringSettingsProvider, SettingsFieldDef, SettingsFieldType, SettingsSchema, SettingsSection};
use acacia_app::{PreparedSettingsApply, SettingsError, SettingsProvider};
use acacia_audio_clock::AudioSendTap;
use acacia_binary::{Table, Value};
use acacia_ecs::Resource;
use serde::Serialize;
use serde::de::{DeserializeOwned, Error as _};
use serde::{Deserialize, Deserializer};

/// Convert decibels to linear gain. 0 dB = 1.0, -inf dB = 0.0.
pub fn db_to_linear(db: f32) -> f32 {
    acacia_audio_core::units::db_to_linear_clamped(db)
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SidechainDuck {
    pub key_bus: acacia_audio_core::AudioBusId,
    pub threshold_db: f32,
    pub ratio: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
}

impl SidechainDuck {
    pub(crate) fn valid(self) -> bool {
        self.threshold_db.is_finite()
            && self.ratio.is_finite()
            && self.ratio >= 1.0
            && self.attack_ms.is_finite()
            && self.attack_ms >= 0.0
            && self.release_ms.is_finite()
            && self.release_ms >= 0.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BusSend {
    pub source: u16,
    pub target: u16,
    pub level: f32,
    pub tap: AudioSendTap,
}

#[cfg(feature = "test-support")]
pub mod mixer;
#[cfg(not(feature = "test-support"))]
mod mixer;
#[cfg(any(feature = "authoring", test, feature = "test-support"))]
#[cfg(feature = "test-support")]
pub mod mixer_schema;
#[cfg(any(feature = "authoring", test, feature = "test-support"))]
#[cfg(not(feature = "test-support"))]
mod mixer_schema;
pub mod output;
#[cfg(feature = "test-support")]
pub mod output_rows;
#[cfg(not(feature = "test-support"))]
mod output_rows;
pub use output_rows::{HapticBusRow, SecondaryOutputRow};
#[cfg(any(feature = "authoring", test, feature = "test-support"))]
#[cfg(feature = "test-support")]
pub mod output_schema;
#[cfg(any(feature = "authoring", test, feature = "test-support"))]
#[cfg(not(feature = "test-support"))]
mod output_schema;
#[cfg(feature = "test-support")]
pub mod table;
#[cfg(not(feature = "test-support"))]
mod table;
pub use mixer::{
    AudioBusConfig, AudioMasterConfig, AudioRetiredBusConfig, AudioSendConfig, AudioSidechainConfig, AudioVcaConfig,
    ConcurrencyGroupConfig,
};
use table::AudioConfigTable;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct AudioMixerSettings {
    pub sample_rate: u32,
    #[serde(default)]
    pub mix_layout: Option<acacia_audio_core::AudioSpeakerLayout>,
    pub buffer_size: u32,
    pub physical_voices: u32,
    pub virtual_voices: u32,
    pub command_queue_capacity: usize,
    pub stream_ring_ms: u32,
    #[serde(default = "acacia_audio_codec::stream::buffers::default_decode_frames")]
    pub stream_decode_frames: u32,
    /// Maximum bytes per filesystem read for encoded playback streams.
    pub stream_read_chunk_bytes: u32,
    #[serde(default = "acacia_audio_codec::stream::buffers::default_refill_percent")]
    pub stream_refill_percent: u32,
    #[serde(default = "acacia_audio_codec::stream::buffers::default_prebuffer_percent")]
    pub stream_prebuffer_percent: u32,
    pub max_stream_voices: u32,
    pub speed_of_sound: f32,
    #[serde(default)]
    pub spatializer: acacia_audio_spatial::spatial::spatializer::AudioSpatializer,
    pub buses: Vec<AudioBusConfig>,
    /// Ids of removed buses, which a bus without an explicit id skips.
    #[serde(default)]
    pub retired_buses: Vec<AudioRetiredBusConfig>,
    #[serde(default)]
    pub master: AudioMasterConfig,
    #[serde(default)]
    pub sends: Vec<AudioSendConfig>,
    #[serde(default)]
    pub vcas: Vec<AudioVcaConfig>,
    /// The game parameters that drive bus state, and the bus levels that feed
    /// parameters. Loaded into the event system, not the graph.
    #[serde(default)]
    pub bus_bindings: crate::AudioBusBindings,
    /// The concurrency groups events and voices join. Scripts may still set up
    /// others at runtime.
    #[serde(default)]
    pub concurrency: Vec<ConcurrencyGroupConfig>,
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
    /// The highest order a soundfield decodes at. One above it plays as this
    /// order; one below it keeps its own.
    #[serde(default)]
    pub ambisonic_order: crate::AmbisonicOrder,
    /// A list, as the settings route takes elements out and not records.
    #[serde(default)]
    pub audio_objects: Vec<crate::AudioObjectConfig>,
    #[serde(default)]
    pub haptic_buses: Vec<HapticBusRow>,
}

impl AudioMixerSettings {
    /// Replaces [`Self::sample_rate`].
    pub fn with_sample_rate(mut self, sample_rate: u32) -> Self {
        self.sample_rate = sample_rate;
        self
    }

    /// Replaces [`Self::mix_layout`].
    pub fn with_mix_layout(mut self, mix_layout: acacia_audio_core::AudioSpeakerLayout) -> Self {
        self.mix_layout = Some(mix_layout);
        self
    }

    /// Replaces [`Self::buffer_size`].
    pub fn with_buffer_size(mut self, buffer_size: u32) -> Self {
        self.buffer_size = buffer_size;
        self
    }

    /// Replaces [`Self::physical_voices`].
    pub fn with_physical_voices(mut self, physical_voices: u32) -> Self {
        self.physical_voices = physical_voices;
        self
    }

    /// Replaces [`Self::virtual_voices`].
    pub fn with_virtual_voices(mut self, virtual_voices: u32) -> Self {
        self.virtual_voices = virtual_voices;
        self
    }

    /// Replaces [`Self::command_queue_capacity`].
    pub fn with_command_queue_capacity(mut self, command_queue_capacity: usize) -> Self {
        self.command_queue_capacity = command_queue_capacity;
        self
    }

    /// Replaces [`Self::stream_ring_ms`].
    pub fn with_stream_ring_ms(mut self, stream_ring_ms: u32) -> Self {
        self.stream_ring_ms = stream_ring_ms;
        self
    }

    /// Replaces [`Self::stream_decode_frames`].
    pub fn with_stream_decode_frames(mut self, stream_decode_frames: u32) -> Self {
        self.stream_decode_frames = stream_decode_frames;
        self
    }

    /// Replaces [`Self::stream_read_chunk_bytes`].
    pub fn with_stream_read_chunk_bytes(mut self, stream_read_chunk_bytes: u32) -> Self {
        self.stream_read_chunk_bytes = stream_read_chunk_bytes;
        self
    }

    /// Replaces [`Self::stream_refill_percent`].
    pub fn with_stream_refill_percent(mut self, stream_refill_percent: u32) -> Self {
        self.stream_refill_percent = stream_refill_percent;
        self
    }

    /// Replaces [`Self::stream_prebuffer_percent`].
    pub fn with_stream_prebuffer_percent(mut self, stream_prebuffer_percent: u32) -> Self {
        self.stream_prebuffer_percent = stream_prebuffer_percent;
        self
    }

    /// Replaces [`Self::max_stream_voices`].
    pub fn with_max_stream_voices(mut self, max_stream_voices: u32) -> Self {
        self.max_stream_voices = max_stream_voices;
        self
    }

    /// Replaces [`Self::speed_of_sound`].
    pub fn with_speed_of_sound(mut self, speed_of_sound: f32) -> Self {
        self.speed_of_sound = speed_of_sound;
        self
    }

    /// Replaces [`Self::spatializer`].
    pub fn with_spatializer(
        mut self,
        spatializer: acacia_audio_spatial::spatial::spatializer::AudioSpatializer,
    ) -> Self {
        self.spatializer = spatializer;
        self
    }

    /// Replaces [`Self::buses`].
    pub fn with_buses(mut self, buses: Vec<AudioBusConfig>) -> Self {
        self.buses = buses;
        self
    }

    /// Replaces [`Self::retired_buses`].
    pub fn with_retired_buses(mut self, retired_buses: Vec<AudioRetiredBusConfig>) -> Self {
        self.retired_buses = retired_buses;
        self
    }

    /// Replaces [`Self::master`].
    pub fn with_master(mut self, master: AudioMasterConfig) -> Self {
        self.master = master;
        self
    }

    /// Replaces [`Self::sends`].
    pub fn with_sends(mut self, sends: Vec<AudioSendConfig>) -> Self {
        self.sends = sends;
        self
    }

    /// Replaces [`Self::vcas`].
    pub fn with_vcas(mut self, vcas: Vec<AudioVcaConfig>) -> Self {
        self.vcas = vcas;
        self
    }

    /// Replaces [`Self::bus_bindings`].
    pub fn with_bus_bindings(mut self, bus_bindings: crate::AudioBusBindings) -> Self {
        self.bus_bindings = bus_bindings;
        self
    }

    /// Replaces [`Self::concurrency`].
    pub fn with_concurrency(mut self, concurrency: Vec<ConcurrencyGroupConfig>) -> Self {
        self.concurrency = concurrency;
        self
    }

    /// Replaces [`Self::output_device`].
    pub fn with_output_device(mut self, output_device: impl Into<String>) -> Self {
        self.output_device = Some(output_device.into());
        self
    }

    /// Replaces [`Self::output_backend`].
    pub fn with_output_backend(mut self, output_backend: crate::AudioBackend) -> Self {
        self.output_backend = Some(output_backend);
        self
    }

    /// Replaces [`Self::output_fallback_backend`].
    pub fn with_output_fallback_backend(mut self, output_fallback_backend: crate::AudioBackend) -> Self {
        self.output_fallback_backend = Some(output_fallback_backend);
        self
    }

    /// Replaces [`Self::output_mode`].
    pub fn with_output_mode(mut self, output_mode: crate::AudioOutputMode) -> Self {
        self.output_mode = output_mode;
        self
    }

    /// Replaces [`Self::secondary_outputs`].
    pub fn with_secondary_outputs(mut self, secondary_outputs: Vec<SecondaryOutputRow>) -> Self {
        self.secondary_outputs = secondary_outputs;
        self
    }

    /// Replaces [`Self::ambisonic_order`].
    pub fn with_ambisonic_order(mut self, ambisonic_order: crate::AmbisonicOrder) -> Self {
        self.ambisonic_order = ambisonic_order;
        self
    }

    /// Replaces [`Self::audio_objects`].
    pub fn with_audio_objects(mut self, audio_objects: Vec<crate::AudioObjectConfig>) -> Self {
        self.audio_objects = audio_objects;
        self
    }

    /// Replaces [`Self::haptic_buses`].
    pub fn with_haptic_buses(mut self, haptic_buses: Vec<HapticBusRow>) -> Self {
        self.haptic_buses = haptic_buses;
        self
    }
}

impl Default for AudioMixerSettings {
    fn default() -> Self {
        Self {
            sample_rate: 48000,
            mix_layout: None,
            buffer_size: 512,
            physical_voices: 64,
            virtual_voices: 512,
            command_queue_capacity: 4096,
            stream_ring_ms: 1500,
            stream_decode_frames: acacia_audio_codec::stream::buffers::default_decode_frames(),
            stream_read_chunk_bytes: acacia_audio_codec::stream::buffers::default_read_chunk_bytes(),
            stream_refill_percent: acacia_audio_codec::stream::buffers::default_refill_percent(),
            stream_prebuffer_percent: acacia_audio_codec::stream::buffers::default_prebuffer_percent(),
            max_stream_voices: 16,
            speed_of_sound: 343.0,
            spatializer: Default::default(),
            retired_buses: Vec::new(),
            master: AudioMasterConfig::default(),
            sends: Vec::new(),
            vcas: Vec::new(),
            bus_bindings: Default::default(),
            concurrency: Vec::new(),
            output_device: None,
            output_backend: None,
            output_fallback_backend: None,
            output_mode: crate::AudioOutputMode::Realtime,
            secondary_outputs: Vec::new(),
            ambisonic_order: Default::default(),
            audio_objects: Vec::new(),
            haptic_buses: Vec::new(),
            buses: vec![
                AudioBusConfig {
                    name: "Music".into(),
                    volume_db: 0.0,
                    ..AudioBusConfig::default()
                },
                AudioBusConfig {
                    name: "SFX".into(),
                    volume_db: 0.0,
                    ..AudioBusConfig::default()
                },
                AudioBusConfig {
                    name: "Voice".into(),
                    volume_db: 0.0,
                    ..AudioBusConfig::default()
                },
                AudioBusConfig {
                    name: "UI".into(),
                    volume_db: 0.0,
                    ..AudioBusConfig::default()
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
        Err(D::Error::custom(format!("{raw} is outside the finite f32 range")))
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
#[cfg(any(feature = "authoring", test, feature = "test-support"))]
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

impl AudioMixerSettings {}

fn validate_concurrency(groups: &[ConcurrencyGroupConfig]) -> Result<(), SettingsError> {
    if groups.len() > crate::event::MAX_CONCURRENCY_GROUPS {
        return Err(SettingsError::InvalidValue {
            field: "concurrency".into(),
            message: format!(
                "at most {} concurrency groups are supported",
                crate::event::MAX_CONCURRENCY_GROUPS
            ),
        });
    }
    let mut names = HashSet::with_capacity(groups.len());
    for (index, group) in groups.iter().enumerate() {
        let invalid = |message: String| SettingsError::InvalidValue {
            field: format!("concurrency[{index}]"),
            message,
        };
        crate::event::validate_group(&group.name, group.settings).map_err(|error| invalid(error.to_string()))?;
        if !names.insert(group.name.as_str()) {
            return Err(invalid(format!("duplicate group '{}'", group.name)));
        }
    }
    Ok(())
}

fn validate_hdr(window: &Option<crate::AudioHdrConfig>, field: impl FnOnce() -> String) -> Result<(), SettingsError> {
    window
        .as_ref()
        .map_or(Ok(()), crate::AudioHdrConfig::validate)
        .map_err(|error| SettingsError::InvalidValue {
            field: field(),
            message: error.to_string(),
        })
}

impl Resource for AudioMixerSettings {}

impl SettingsProvider for AudioMixerSettings {
    const KEY: &'static str = "audio_mixer";
    const TYPE_NAME: Option<&'static str> = Some("acacia.audio.audiomixersettings");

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

    fn prepare_apply(self, _world: &acacia_ecs::World) -> Result<PreparedSettingsApply, SettingsError> {
        self.validate()?;
        Ok(Box::new(move |world| {
            runtime_apply::apply(world, &self);
            world.insert_resource(self);
        }))
    }
}

#[cfg(any(feature = "authoring", test, feature = "test-support"))]
impl AuthoringSettingsProvider for AudioMixerSettings {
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
                            variants: Some(crate::AudioBackend::ALL.iter().map(|backend| crate::engine::backend_id(*backend).into()).collect()),
                        },
                        SettingsFieldDef {
                            key: "output_fallback_backend".into(),
                            label: "Fallback Output Backend".into(),
                            field_type: SettingsFieldType::Enum,
                            tooltip: Some("Optional backend used when the selected output cannot open or recover".into()),
                            range: None,
                            variants: Some(crate::AudioBackend::ALL.iter().map(|backend| crate::engine::backend_id(*backend).into()).collect()),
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
                                vec!["panning".into(), "hrtf".into()]
                            } else {
                                vec!["panning".into()]
                            }),
                        },
                    ],
                },
                output_schema::section(),
                mixer_schema::section(),
            ],
        }
    }
}

mod runtime_apply;
pub use runtime_apply::register as register_runtime_apply;

mod internal;
pub use internal::AudioConfigInternal;

pub use runtime_apply::register_event as register_event_apply;
