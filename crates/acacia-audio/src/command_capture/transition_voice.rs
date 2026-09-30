use super::{
    RecordedPlayback, RecordedVoiceStart,
    effects::BorrowedEffectChain,
    source::{BorrowedPlayback, BorrowedSource},
};
use crate::{
    AudioError, AutomationCurve, AutomationPoint, Fade,
    mixer::state::{ActiveVoice, VoiceSampleSource},
    voice::source::VoiceState,
};
use serde::{Deserialize, Serialize};

pub use crate::voice::fade::RecordedFade;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedPreparedVoice<P = RecordedPlayback, A = Vec<AutomationPoint>> {
    pub playback: P,
    pub paused: bool,
    pub fade: RecordedFade,
    pub ducking: RecordedFade,
    pub ducking_sample: u64,
    pub volume_fade: RecordedFade,
    pub tape: RecordedFade,
    pub seek_ramp: RecordedFade,
    pub gain_automation: A,
    pub pan_automation: A,
    pub transpose_automation: A,
    pub send_automation: [A; crate::voice::routing::MAX_VOICE_SENDS],
    pub analyzers: Vec<Option<super::RecordedAnalyzer>>,
}

pub(super) type BorrowedPreparedVoice<'a> =
    RecordedPreparedVoice<BorrowedPlayback<'a>, &'a [AutomationPoint]>;

impl<'a> BorrowedPreparedVoice<'a> {
    pub(super) fn capture(voice: &'a ActiveVoice) -> Option<Self> {
        let source = match &voice.sample_source {
            VoiceSampleSource::Buffer(samples) if voice.release_source.is_none() => {
                BorrowedSource::Buffer {
                    source: crate::voice::source::VoiceSource::Buffer,
                    samples,
                    sample_rate: voice.clip_sample_rate,
                    channels: voice.clip_channels,
                }
            }
            VoiceSampleSource::Stream(stream) => BorrowedSource::Stream {
                stream: stream.recorded_initial_stream()?,
                release: match &voice.release_source {
                    Some(release) => Some(release.recorded_initial_stream()?),
                    None => None,
                },
            },
            _ => return None,
        };
        if voice.clip_channels == 0
            || voice.spatializer.is_some()
            || voice.pending_seek.is_some()
            || voice.pending_stop.is_some()
            || voice.resample_phase != 0.0
            || voice.tail_remaining.is_some()
            || !matches!(voice.state, VoiceState::Playing | VoiceState::Paused)
        {
            return None;
        }
        let mut modulators = [None; crate::MAX_MODULATORS];
        for (slot, state) in modulators.iter_mut().zip(&voice.modulators) {
            if let Some(state) = state {
                *slot = Some(state.initial_definition()?);
            }
        }
        let start = RecordedVoiceStart {
            effects: BorrowedEffectChain::capture(&voice.effects)?,
            ambisonic: voice
                .ambisonic
                .as_ref()
                .map(|value| (value.options, value.source_rotation)),
            mix_matrix: voice.mix_matrix.clone(),
            default_mix_matrix: voice.default_mix_matrix.clone(),
            time_stretch: voice
                .time_stretch
                .as_ref()
                .map(|value| super::source::BorrowedTimeStretch::capture(value))
                .transpose()
                .ok()?,
            ducking: Default::default(),
            key_off: voice.key_off,
            modulators,
            sends: voice.sends,
            listeners: voice.listeners,
            bus: voice.bus,
            priority: voice.priority,
            protected: voice.protected,
            evicted_voice: voice.evicted_voice,
            start_at: voice
                .start_at
                .as_ref()
                .map(super::RecordedScheduledTime::from),
            start_frame: voice.playback_position / u64::from(voice.clip_channels),
            looping: voice.looping,
            loop_region: voice.loop_region.clone(),
            fade_in: Fade::NONE,
            volume: voice.volume,
            playback_rate: voice.playback_rate,
            pan: voice.pan,
            spatial: voice.spatial.clone(),
        };
        Some(Self {
            playback: BorrowedPlayback {
                voice_id: voice.id,
                start,
                source,
            },
            paused: voice.state == VoiceState::Paused,
            fade: RecordedFade::capture(&voice.fade)?,
            ducking: RecordedFade::capture(&voice.ducking_fade)?,
            ducking_sample: voice.ducking_sample,
            volume_fade: RecordedFade::capture(&voice.volume_fade)?,
            tape: RecordedFade::capture(&voice.tape)?,
            seek_ramp: RecordedFade::capture(&voice.seek_ramp)?,
            gain_automation: voice.gain_automation.points(),
            pan_automation: voice.pan_automation.points(),
            transpose_automation: voice.transpose_automation.points(),
            send_automation: std::array::from_fn(|slot| voice.send_automation[slot].points()),
            analyzers: voice
                .pcm
                .iter()
                .map(|analyzer| match analyzer {
                    Some(analyzer) => {
                        Some(Some(super::RecordedAnalyzer::capture(analyzer.as_ref())?))
                    }
                    None => Some(None),
                })
                .collect::<Option<_>>()?,
        })
    }
}

impl RecordedPreparedVoice {
    pub(super) fn validate(&self, rate: u32) -> Result<(), AudioError> {
        let prepared_clip = match &self.playback.source {
            super::RecordedSource::Buffer { .. } => true,
            super::RecordedSource::Stream { stream, release } => {
                stream.claimed_cursor.is_some()
                    && release
                        .as_ref()
                        .is_none_or(|release| release.claimed_cursor.is_some())
            }
            _ => false,
        };
        if !prepared_clip {
            return Err(super::replay::invalid(
                "transition replacement must be a clip",
            ));
        }
        self.playback.validate(rate)?;
        if self.analyzers.len() != crate::pcm::MAX_SUBSCRIPTIONS {
            return Err(super::replay::invalid("invalid voice analyzer count"));
        }
        for analyzer in self.analyzers.iter().flatten() {
            analyzer.validate()?;
        }
        self.fade.validate()?;
        self.ducking.validate()?;
        self.volume_fade.validate()?;
        self.tape.validate()?;
        self.seek_ramp.validate()?;
        AutomationCurve::new(&self.gain_automation)?.validate_range(0.0, f32::MAX)?;
        AutomationCurve::new(&self.pan_automation)?.validate_range(-1.0, 1.0)?;
        AutomationCurve::new(&self.transpose_automation)?.validate_range(-24.0, 24.0)?;
        for curve in &self.send_automation {
            AutomationCurve::new(curve)?.validate_range(0.0, f32::MAX)?;
        }
        Ok(())
    }

    pub(super) fn prepare(
        self,
        layout: &crate::SpeakerLayout,
        rate: u32,
        context: &mut super::graph_replay::ReplayContext,
    ) -> Result<ActiveVoice, AudioError> {
        self.validate(rate)?;
        let command = self.playback.prepare(layout, rate, context)?;
        let mut voice = ActiveVoice::from_prepared(command, rate)?;
        for (slot, analyzer) in voice.pcm.iter_mut().zip(self.analyzers) {
            *slot = analyzer
                .map(|analyzer| context.analyzers.prepare(analyzer))
                .transpose()?;
        }
        if self.paused {
            voice.state = VoiceState::Paused;
        }
        voice.fade = self.fade.prepare();
        voice.ducking_fade = self.ducking.prepare();
        voice.ducking_sample = self.ducking_sample;
        voice.volume_fade = self.volume_fade.prepare();
        voice.tape = self.tape.prepare();
        voice.seek_ramp = self.seek_ramp.prepare();
        voice.gain_automation = AutomationCurve::new(&self.gain_automation)?;
        voice.pan_automation = AutomationCurve::new(&self.pan_automation)?;
        voice.transpose_automation = AutomationCurve::new(&self.transpose_automation)?;
        for (curve, points) in voice.send_automation.iter_mut().zip(self.send_automation) {
            *curve = AutomationCurve::new(&points)?;
        }
        Ok(voice)
    }
}
