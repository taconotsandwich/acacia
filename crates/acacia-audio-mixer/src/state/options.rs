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
#[non_exhaustive]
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

impl AudioPlayOptions {
    /// Replaces [`Self::ambisonic`].
    pub fn with_ambisonic(mut self, ambisonic: acacia_audio_spatial::AudioAmbisonicOptions) -> Self {
        self.ambisonic = Some(ambisonic);
        self
    }

    /// Replaces [`Self::mix_matrix`].
    pub fn with_mix_matrix(mut self, mix_matrix: acacia_audio_core::AudioChannelMixMatrix) -> Self {
        self.mix_matrix = Some(mix_matrix);
        self
    }

    /// Replaces [`Self::concurrency`].
    pub fn with_concurrency(mut self, concurrency: acacia_audio_core::AudioConcurrencyOptions) -> Self {
        self.concurrency = concurrency;
        self
    }

    /// Replaces [`Self::time_stretch`].
    pub fn with_time_stretch(
        mut self,
        time_stretch: acacia_audio_voice::voice::time_stretch::AudioTimeStretchOptions,
    ) -> Self {
        self.time_stretch = time_stretch;
        self
    }

    /// Replaces [`Self::spatializer`].
    pub fn with_spatializer(mut self, spatializer: AudioSpatializer) -> Self {
        self.spatializer = Some(spatializer);
        self
    }

    /// Replaces [`Self::listeners`].
    pub fn with_listeners(mut self, listeners: acacia_audio_spatial::AudioListenerSelection) -> Self {
        self.listeners = listeners;
        self
    }

    /// Replaces [`Self::bus`].
    pub fn with_bus(mut self, bus: AudioBusId) -> Self {
        self.bus = bus;
        self
    }

    /// Replaces [`Self::volume`].
    pub fn with_volume(mut self, volume: f32) -> Self {
        self.volume = volume;
        self
    }

    /// Replaces [`Self::playback_rate`].
    pub fn with_playback_rate(mut self, playback_rate: f32) -> Self {
        self.playback_rate = playback_rate;
        self
    }

    /// Replaces [`Self::pan`].
    pub fn with_pan(mut self, pan: f32) -> Self {
        self.pan = pan;
        self
    }

    /// Replaces [`Self::start_time`].
    pub fn with_start_time(mut self, start_time: f32) -> Self {
        self.start_time = start_time;
        self
    }

    /// Replaces [`Self::looping`].
    pub fn with_looping(mut self, looping: bool) -> Self {
        self.looping = looping;
        self
    }

    /// Replaces [`Self::loop_region`].
    pub fn with_loop_region(mut self, loop_region: std::ops::Range<u64>) -> Self {
        self.loop_region = Some(loop_region);
        self
    }

    /// Replaces [`Self::marker_positions`].
    pub fn with_marker_positions(mut self, marker_positions: Vec<f32>) -> Self {
        self.marker_positions = marker_positions;
        self
    }

    /// Replaces [`Self::use_clip_markers`].
    pub fn with_use_clip_markers(mut self, use_clip_markers: bool) -> Self {
        self.use_clip_markers = use_clip_markers;
        self
    }

    /// Replaces [`Self::priority`].
    pub fn with_priority(mut self, priority: acacia_audio_core::AudioPriority) -> Self {
        self.priority = priority;
        self
    }

    /// Replaces [`Self::fade_in`].
    pub fn with_fade_in(mut self, fade_in: AudioFade) -> Self {
        self.fade_in = fade_in;
        self
    }

    /// Replaces [`Self::attenuation`].
    pub fn with_attenuation(mut self, attenuation: AudioAttenuation) -> Self {
        self.attenuation = Some(attenuation);
        self
    }

    /// Replaces [`Self::cone`].
    pub fn with_cone(mut self, cone: acacia_audio_spatial::AudioCone) -> Self {
        self.cone = Some(cone);
        self
    }

    /// Replaces [`Self::occlusion`].
    pub fn with_occlusion(mut self, occlusion: acacia_audio_spatial::AudioOcclusion) -> Self {
        self.occlusion = occlusion;
        self
    }

    /// Replaces [`Self::placement`].
    pub fn with_placement(mut self, placement: AudioPlacement) -> Self {
        self.placement = Some(placement);
        self
    }

    /// Replaces [`Self::start_at`].
    pub fn with_start_at(mut self, start_at: acacia_audio_clock::AudioScheduledTime) -> Self {
        self.start_at = Some(start_at);
        self
    }

    /// Replaces [`Self::quantize`].
    pub fn with_quantize(mut self, quantize: acacia_audio_clock::Quantization) -> Self {
        self.quantize = Some(quantize);
        self
    }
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
