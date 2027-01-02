use acacia_audio_clock::AudioFade;
use acacia_audio_core::AudioBusId;
use acacia_audio_spatial::AudioAttenuation;
use acacia_audio_spatial::AudioSpatializer;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_core::Entity;
#[cfg(feature = "dimension-2d")]
use acacia_core::Vector2;
#[cfg(feature = "dimension-3d")]
use acacia_core::Vector3;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AudioPlacement {
    #[cfg(feature = "dimension-3d")]
    At3D(Vector3),
    #[cfg(feature = "dimension-3d")]
    Attached3D(Entity),
    #[cfg(feature = "dimension-2d")]
    At2D(Vector2),
    #[cfg(feature = "dimension-2d")]
    Attached2D(Entity),
}

#[derive(Debug, Clone, PartialEq)]
pub struct AudioPlayOptions {
    pub ambisonic: Option<acacia_audio_spatial::AudioAmbisonicOptions>,
    pub mix_matrix: Option<acacia_audio_core::AudioChannelMixMatrix>,
    pub concurrency: acacia_audio_core::AudioConcurrencyOptions,
    pub time_stretch: acacia_audio_voice::voice::time_stretch::AudioTimeStretchOptions,
    pub spatializer: Option<AudioSpatializer>,
    pub listeners: acacia_audio_spatial::AudioListenerSelection,
    pub bus: AudioBusId,
    pub volume: f32,
    /// Coupled source speed and pitch multiplier, clamped to 1/16..=4.
    /// Use `time_stretch` for independent tempo and transposition.
    pub playback_rate: f32,
    pub pan: f32,
    pub start_time: f32,
    pub looping: bool,
    pub loop_region: Option<std::ops::Range<u64>>,
    pub marker_positions: Vec<f32>,
    /// Use the clip's cue table when no explicit marker positions are supplied.
    pub use_clip_markers: bool,
    pub priority: acacia_audio_core::AudioPriority,
    pub fade_in: AudioFade,
    pub attenuation: Option<AudioAttenuation>,
    pub cone: Option<acacia_audio_spatial::AudioCone>,
    pub occlusion: acacia_audio_spatial::AudioOcclusion,
    pub placement: Option<AudioPlacement>,
    pub start_at: Option<acacia_audio_clock::AudioScheduledTime>,
    pub quantize: Option<acacia_audio_clock::Quantization>,
}

impl Default for AudioPlayOptions {
    fn default() -> Self {
        Self {
            ambisonic: None,
            mix_matrix: None,
            concurrency: Default::default(),
            time_stretch: Default::default(),
            bus: AudioBusId::MASTER,
            spatializer: None,
            listeners: Default::default(),
            volume: 1.0,
            playback_rate: 1.0,
            pan: 0.0,
            start_time: 0.0,
            looping: false,
            loop_region: None,
            marker_positions: Vec::new(),
            use_clip_markers: true,
            priority: acacia_audio_core::AudioPriority::default(),
            fade_in: AudioFade::IMMEDIATE,
            attenuation: None,
            cone: None,
            occlusion: Default::default(),
            placement: None,
            start_at: None,
            quantize: None,
        }
    }
}
