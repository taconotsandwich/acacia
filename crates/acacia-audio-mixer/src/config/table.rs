use super::{
    AudioBusConfig, AudioMasterConfig, AudioMixerSettings, AudioRetiredBusConfig, AudioSendConfig, AudioVcaConfig,
    ConcurrencyGroupConfig, deserialize_device_id, deserialize_finite_float,
};
use serde::Deserialize;
#[cfg(any(feature = "authoring", test, feature = "test-support"))]
use serde::Serialize;
#[derive(Deserialize)]
#[cfg_attr(any(feature = "authoring", test, feature = "test-support"), derive(Serialize))]
#[serde(default)]
pub(super) struct AudioConfigTable {
    sample_rate: u32,
    mix_layout: Option<acacia_audio_core::AudioSpeakerLayout>,
    buffer_size: u32,
    physical_voices: u32,
    virtual_voices: u32,
    command_queue_capacity: usize,
    stream_ring_ms: u32,
    stream_decode_frames: u32,
    stream_read_chunk_bytes: u32,
    stream_refill_percent: u32,
    stream_prebuffer_percent: u32,
    max_stream_voices: u32,
    #[serde(deserialize_with = "deserialize_finite_float")]
    speed_of_sound: f32,
    spatializer: acacia_audio_spatial::spatial::spatializer::AudioSpatializer,
    buses: Vec<AudioBusConfig>,
    retired_buses: Vec<AudioRetiredBusConfig>,
    master: AudioMasterConfig,
    sends: Vec<AudioSendConfig>,
    vcas: Vec<AudioVcaConfig>,
    #[serde(skip_serializing_if = "no_bindings")]
    bus_bindings: crate::AudioBusBindings,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    concurrency: Vec<ConcurrencyGroupConfig>,
    #[serde(deserialize_with = "deserialize_device_id")]
    output_device: Option<String>,
    output_backend: Option<crate::AudioBackend>,
    output_fallback_backend: Option<crate::AudioBackend>,
    output_mode: crate::AudioOutputMode,
}

/// A mixer without bus bindings says nothing about them in its file.
#[cfg(any(feature = "authoring", test, feature = "test-support"))]
fn no_bindings(table: &crate::AudioBusBindings) -> bool {
    *table == crate::AudioBusBindings::default()
}

impl Default for AudioConfigTable {
    fn default() -> Self {
        let config = AudioMixerSettings::default();
        Self {
            sample_rate: config.sample_rate,
            mix_layout: config.mix_layout.clone(),
            buffer_size: config.buffer_size,
            physical_voices: config.physical_voices,
            virtual_voices: config.virtual_voices,
            command_queue_capacity: config.command_queue_capacity,
            stream_ring_ms: config.stream_ring_ms,
            stream_decode_frames: config.stream_decode_frames,
            stream_read_chunk_bytes: config.stream_read_chunk_bytes,
            stream_refill_percent: config.stream_refill_percent,
            stream_prebuffer_percent: config.stream_prebuffer_percent,
            max_stream_voices: config.max_stream_voices,
            speed_of_sound: config.speed_of_sound,
            spatializer: config.spatializer.clone(),
            buses: config.buses,
            retired_buses: config.retired_buses,
            master: config.master,
            sends: config.sends,
            vcas: config.vcas,
            bus_bindings: config.bus_bindings,
            concurrency: config.concurrency,
            output_device: config.output_device,
            output_backend: config.output_backend,
            output_fallback_backend: config.output_fallback_backend,
            output_mode: config.output_mode,
        }
    }
}

impl From<AudioConfigTable> for AudioMixerSettings {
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
            stream_read_chunk_bytes: table.stream_read_chunk_bytes,
            stream_refill_percent: table.stream_refill_percent,
            stream_prebuffer_percent: table.stream_prebuffer_percent,
            max_stream_voices: table.max_stream_voices,
            speed_of_sound: table.speed_of_sound,
            spatializer: table.spatializer,
            buses: table.buses,
            retired_buses: table.retired_buses,
            master: table.master,
            sends: table.sends,
            vcas: table.vcas,
            bus_bindings: table.bus_bindings,
            concurrency: table.concurrency,
            output_device: table.output_device,
            output_backend: table.output_backend,
            output_fallback_backend: table.output_fallback_backend,
            output_mode: table.output_mode,
            ..Default::default()
        }
    }
}

impl From<&AudioMixerSettings> for AudioConfigTable {
    fn from(config: &AudioMixerSettings) -> Self {
        Self {
            sample_rate: config.sample_rate,
            mix_layout: config.mix_layout.clone(),
            buffer_size: config.buffer_size,
            physical_voices: config.physical_voices,
            virtual_voices: config.virtual_voices,
            command_queue_capacity: config.command_queue_capacity,
            stream_ring_ms: config.stream_ring_ms,
            stream_decode_frames: config.stream_decode_frames,
            stream_read_chunk_bytes: config.stream_read_chunk_bytes,
            stream_refill_percent: config.stream_refill_percent,
            stream_prebuffer_percent: config.stream_prebuffer_percent,
            max_stream_voices: config.max_stream_voices,
            speed_of_sound: config.speed_of_sound,
            spatializer: config.spatializer.clone(),
            buses: config.buses.clone(),
            retired_buses: config.retired_buses.clone(),
            master: config.master.clone(),
            sends: config.sends.clone(),
            vcas: config.vcas.clone(),
            bus_bindings: config.bus_bindings.clone(),
            concurrency: config.concurrency.clone(),
            output_device: config.output_device.clone(),
            output_backend: config.output_backend,
            output_fallback_backend: config.output_fallback_backend,
            output_mode: config.output_mode,
        }
    }
}
