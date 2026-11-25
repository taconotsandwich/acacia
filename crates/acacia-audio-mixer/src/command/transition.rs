use super::*;
use acacia_audio_source_graph::runtime::replacement::GraphVoiceInternal;

use crate::mixer::state::{ActiveVoice, VoiceSampleSource};

/// Replacement voices prepared off the render thread for one event transport jump.
#[derive(Debug)]
pub struct VoiceTransition {
    #[cfg(feature = "test-support")]
    pub voices: Box<[Option<ActiveVoice>]>,
    #[cfg(not(feature = "test-support"))]
    pub(crate) voices: Box<[Option<ActiveVoice>]>,
    #[cfg(feature = "test-support")]
    pub old: Box<[VoiceId]>,
    #[cfg(not(feature = "test-support"))]
    pub(crate) old: Box<[VoiceId]>,
    #[cfg(feature = "test-support")]
    pub start: Arc<acacia_audio_voice::voice::group::GroupStart>,
    #[cfg(not(feature = "test-support"))]
    pub(crate) start: Arc<acacia_audio_voice::voice::group::GroupStart>,
    #[cfg(feature = "test-support")]
    pub progress: Arc<crate::event::transition_status::TransitionProgress>,
    #[cfg(not(feature = "test-support"))]
    pub(crate) progress: Arc<crate::event::transition_status::TransitionProgress>,
    #[cfg(feature = "test-support")]
    pub at: u64,
    #[cfg(not(feature = "test-support"))]
    pub(crate) at: u64,
    #[cfg(feature = "test-support")]
    pub fade_at: Option<u64>,
    #[cfg(not(feature = "test-support"))]
    pub(crate) fade_at: Option<u64>,
    #[cfg(feature = "test-support")]
    pub fade_ready: bool,
    #[cfg(not(feature = "test-support"))]
    pub(crate) fade_ready: bool,
    #[cfg(feature = "test-support")]
    pub fade: Fade,
    #[cfg(not(feature = "test-support"))]
    pub(crate) fade: Fade,
    #[cfg(feature = "test-support")]
    pub late_policy: crate::TransitionLatePolicy,
    #[cfg(not(feature = "test-support"))]
    pub(crate) late_policy: crate::TransitionLatePolicy,
    #[cfg(feature = "test-support")]
    pub overlap: bool,
    #[cfg(not(feature = "test-support"))]
    pub(crate) overlap: bool,
    #[cfg(feature = "test-support")]
    pub bridge: Option<TransitionBridge>,
    #[cfg(not(feature = "test-support"))]
    pub(crate) bridge: Option<TransitionBridge>,
    #[cfg(feature = "test-support")]
    pub rate: u32,
    #[cfg(not(feature = "test-support"))]
    pub(crate) rate: u32,
    #[cfg(feature = "test-support")]
    pub stopping: bool,
    #[cfg(not(feature = "test-support"))]
    pub(crate) stopping: bool,
    #[cfg(feature = "test-support")]
    pub _storage: acacia_audio_core::memory::MemoryReservation,
    #[cfg(not(feature = "test-support"))]
    pub(crate) _storage: acacia_audio_core::memory::MemoryReservation,
}

#[derive(Debug)]
pub struct TransitionBridge {
    pub slot: usize,
    pub voice: VoiceId,
    pub start: Arc<acacia_audio_voice::voice::group::GroupStart>,
    pub remaining: u64,
    pub last_sample: Option<u64>,
    pub running: bool,
    pub fading: bool,
}

impl VoiceTransition {
    pub(crate) fn admission_count(&self) -> usize {
        if self
            .bridge
            .as_ref()
            .is_some_and(|bridge| bridge.last_sample.is_none())
        {
            1
        } else {
            self.voices.iter().flatten().count()
        }
    }

    pub(crate) fn waiting_for_data(&self) -> bool {
        self.late_policy == crate::TransitionLatePolicy::WaitForReady
            && !self.start.primed()
            && !self.start.cancelled()
    }
    test_access! {

        pub(crate) fn contains(&self, id: VoiceId) -> bool {
            self.voices.iter().flatten().any(|voice| voice.id == id)
        }
    }

    pub(crate) fn report(
        &self,
        state: acacia_audio_voice::voice::monitor::PlaybackState,
        sample: u64,
    ) {
        if state.is_terminal() {
            if let Some(bridge) = &self.bridge {
                bridge.start.cancel();
            }
            if state == acacia_audio_voice::voice::monitor::PlaybackState::Rejected {
                self.start.reject();
            } else {
                self.start.cancel();
            }
        }
        for voice in self.voices.iter().flatten() {
            voice.report(state, sample);
        }
    }

    pub(crate) fn route_delivery(
        &mut self,
        queue: acacia_audio_voice::voice::monitor::delivery::DeliveryQueue,
    ) {
        for voice in self.voices.iter_mut().flatten() {
            if let Some(monitor) = &mut voice.monitor {
                monitor.route_voice_delivery(queue.clone(), &mut voice.marker_writer);
            }
            if let VoiceSampleSource::Stream(source) = &mut voice.sample_source {
                source.route_delivery(queue.clone());
            }
            if let Some(release) = &mut voice.release_source {
                release.route_delivery(queue.clone());
            }
        }
    }
}

impl ActiveVoice {}

pub trait ActiveVoiceInternal: Sized {
    /// Claims streams and constructs replacement render state on the game thread.
    fn from_prepared(
        command: AudioCommand,
        rate: u32,
    ) -> Result<Self, acacia_audio_core::AudioError>;
}

impl ActiveVoiceInternal for ActiveVoice {
    /// Claims streams and constructs replacement render state on the game thread.
    fn from_prepared(
        command: AudioCommand,
        rate: u32,
    ) -> Result<Self, acacia_audio_core::AudioError> {
        Ok(match command {
            AudioCommand::PlayVoice {
                voice_id,
                clip_data,
                clip_sample_rate,
                clip_channels,
                start,
                ..
            } => Self::new(
                voice_id,
                VoiceSampleSource::Buffer(clip_data),
                clip_sample_rate,
                clip_channels,
                start,
                rate,
                4.0,
            ),
            AudioCommand::PlayStream {
                voice_id,
                stream,
                release,
                start,
            } => {
                let source = stream.claim();
                let (source_rate, channels) = (source.sample_rate(), source.channels());
                let mut voice = Self::new(
                    voice_id,
                    VoiceSampleSource::Stream(source),
                    source_rate,
                    channels,
                    start,
                    rate,
                    4.0,
                );
                voice.release_source = release.map(|release| release.claim());
                voice
            }
            AudioCommand::PlayOscillator {
                voice_id,
                oscillator,
                start,
            } => Self::new(
                voice_id,
                VoiceSampleSource::Oscillator(
                    acacia_audio_voice::voice::oscillator::Oscillator::new(oscillator),
                ),
                rate,
                1,
                start,
                rate,
                4.0,
            ),
            AudioCommand::PlayMidi {
                voice_id,
                sampler,
                start,
            } => Self::new(
                voice_id,
                VoiceSampleSource::Midi(sampler),
                rate,
                1,
                start,
                rate,
                4.0,
            ),
            AudioCommand::PlayGranular {
                voice_id,
                granular,
                start,
            } => Self::new(
                voice_id,
                VoiceSampleSource::Granular(granular),
                rate,
                1,
                start,
                rate,
                4.0,
            ),
            AudioCommand::PlaySourceGraph {
                voice_id,
                graph,
                start,
            } => {
                let channels = graph.channels() as u16;
                let sample_rate = graph.sample_rate();
                Self::new(
                    voice_id,
                    VoiceSampleSource::Graph(graph),
                    sample_rate,
                    channels,
                    start,
                    rate,
                    4.0,
                )
            }
            _ => {
                return Err(acacia_audio_core::AudioError::InvalidEvent(
                    "replacement must be a prepared voice".into(),
                ));
            }
        })
    }
}

#[allow(clippy::too_many_arguments)]
pub trait VoiceTransitionInternal {
    fn from_parts(
        voices: Box<[Option<ActiveVoice>]>,
        old: Box<[VoiceId]>,
        start: Arc<acacia_audio_voice::voice::group::GroupStart>,
        progress: Arc<crate::event::transition_status::TransitionProgress>,
        at: u64,
        fade_at: Option<u64>,
        fade_ready: bool,
        fade: Fade,
        late_policy: crate::TransitionLatePolicy,
        overlap: bool,
        bridge: Option<TransitionBridge>,
        rate: u32,
        stopping: bool,
        _storage: acacia_audio_core::memory::MemoryReservation,
    ) -> Self;
}
impl VoiceTransitionInternal for VoiceTransition {
    fn from_parts(
        voices: Box<[Option<ActiveVoice>]>,
        old: Box<[VoiceId]>,
        start: Arc<acacia_audio_voice::voice::group::GroupStart>,
        progress: Arc<crate::event::transition_status::TransitionProgress>,
        at: u64,
        fade_at: Option<u64>,
        fade_ready: bool,
        fade: Fade,
        late_policy: crate::TransitionLatePolicy,
        overlap: bool,
        bridge: Option<TransitionBridge>,
        rate: u32,
        stopping: bool,
        _storage: acacia_audio_core::memory::MemoryReservation,
    ) -> Self {
        Self {
            voices,
            old,
            start,
            progress,
            at,
            fade_at,
            fade_ready,
            fade,
            late_policy,
            overlap,
            bridge,
            rate,
            stopping,
            _storage,
        }
    }
}
