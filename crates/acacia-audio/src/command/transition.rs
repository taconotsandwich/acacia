use super::*;
use crate::mixer::state::{ActiveVoice, VoiceSampleSource};

/// Replacement voices prepared off the render thread for one event transport jump.
#[derive(Debug)]
pub struct VoiceTransition {
    pub(crate) voices: Box<[Option<ActiveVoice>]>,
    pub(crate) old: Box<[VoiceId]>,
    pub(crate) start: Arc<crate::voice::group::GroupStart>,
    pub(crate) progress: Arc<crate::event::transition_status::TransitionProgress>,
    pub(crate) at: u64,
    pub(crate) fade_at: Option<u64>,
    pub(crate) fade_ready: bool,
    pub(crate) fade: Fade,
    pub(crate) late_policy: crate::TransitionLatePolicy,
    pub(crate) overlap: bool,
    pub(crate) bridge: Option<TransitionBridge>,
    pub(crate) rate: u32,
    pub(crate) stopping: bool,
    pub(crate) _storage: crate::memory::MemoryReservation,
}

#[derive(Debug)]
pub(crate) struct TransitionBridge {
    pub slot: usize,
    pub voice: VoiceId,
    pub start: Arc<crate::voice::group::GroupStart>,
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

    pub(crate) fn contains(&self, id: VoiceId) -> bool {
        self.voices.iter().flatten().any(|voice| voice.id == id)
    }

    pub(crate) fn report(&self, state: crate::PlaybackState, sample: u64) {
        if state.is_terminal() {
            if let Some(bridge) = &self.bridge {
                bridge.start.cancel();
            }
            if state == crate::PlaybackState::Rejected {
                self.start.reject();
            } else {
                self.start.cancel();
            }
        }
        for voice in self.voices.iter().flatten() {
            voice.report(state, sample);
        }
    }

    pub(crate) fn route_delivery(&mut self, queue: crate::voice::monitor::delivery::DeliveryQueue) {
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

impl ActiveVoice {
    /// Claims streams and constructs replacement render state on the game thread.
    pub(crate) fn from_prepared(
        command: AudioCommand,
        rate: u32,
    ) -> Result<Self, crate::AudioError> {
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
                VoiceSampleSource::Oscillator(crate::voice::oscillator::Oscillator::new(
                    oscillator,
                )),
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
                return Err(crate::AudioError::InvalidEvent(
                    "replacement must be a prepared voice".into(),
                ));
            }
        })
    }
}
