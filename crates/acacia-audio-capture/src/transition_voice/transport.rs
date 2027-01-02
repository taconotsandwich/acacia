use super::*;
use acacia_audio_midi::sampler::SamplerInternal;

use acacia_audio_mixer::mixer::state::{reverb_zones::ReverbSends, stop::PendingStop};

use acacia_audio_clock::{AudioSendTap, clock::deadline::RecordedScheduledTime};
use acacia_audio_spatial::MAX_REVERB_BUSES;
use acacia_audio_voice::voice::routing::VoiceSend;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedPendingStop {
    pub at: RecordedScheduledTime,
    pub fade: AudioFade,
    pub started: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedVoiceTransport<S = Vec<u8>, M = Box<acacia_audio_midi::sampler::recording::RecordedMidiSampler>> {
    pub seek: Option<RecordedPendingSeek<S, M>>,
    pub stop: Option<RecordedPendingStop>,
    pub tail_remaining: Option<usize>,
    pub effect_tail: usize,
    pub compensation_tail: usize,
    pub routing_epoch: u64,
    pub transition_out: bool,
    pub sounded: bool,
    pub cut: bool,
}

impl<'a>
    RecordedVoiceTransport<
        acacia_audio_mixer::processor_snapshot::BorrowedSnapshot<'a>,
        acacia_audio_midi::sampler::recording::BorrowedMidiSampler<'a>,
    >
{
    pub(super) fn capture(voice: &'a ActiveVoice) -> Option<Self> {
        let seek = match &voice.pending_seek {
            Some(pending) => Some(RecordedPendingSeek::capture(pending)?),
            None => None,
        };
        Some(Self {
            seek,
            stop: voice.pending_stop.as_ref().map(|pending| RecordedPendingStop {
                at: (&pending.at).into(),
                fade: pending.fade,
                started: pending.started,
            }),
            tail_remaining: voice.tail_remaining,
            effect_tail: voice.effect_tail,
            compensation_tail: voice.compensation_tail,
            routing_epoch: voice.routing_epoch,
            transition_out: voice.transition_out,
            sounded: voice.sounded,
            cut: voice.cut,
        })
    }
}

impl RecordedVoiceTransport {
    pub(super) fn validate(&self) -> Result<(), AudioError> {
        if let Some(seek) = &self.seek {
            seek.validate()?;
        }
        if let Some(stop) = &self.stop {
            stop.at.validate()?;
            if !stop.fade.seconds.is_finite() || stop.fade.seconds < 0.0 {
                return Err(crate::replay::invalid("invalid pending stop fade"));
            }
        }
        Ok(())
    }

    pub(super) fn restore(
        self,
        voice: &mut ActiveVoice,
        context: &mut crate::graph_replay::ReplayContext,
    ) -> Result<(), AudioError> {
        voice.pending_seek = self
            .seek
            .map(|seek| seek.prepare(voice.clip_sample_rate, context))
            .transpose()?;
        if let (VoiceSampleSource::Midi(current), Some(pending)) = (&voice.sample_source, &mut voice.pending_seek)
            && let acacia_audio_mixer::mixer::state::playhead::SeekTarget::Midi(next) = &mut pending.target
        {
            next.bind_monitor(current.monitor());
        }
        voice.pending_stop = self
            .stop
            .map(|stop| {
                Ok::<_, AudioError>(PendingStop {
                    at: context.schedule.time(stop.at)?,
                    fade: stop.fade,
                    started: stop.started,
                })
            })
            .transpose()?;
        voice.tail_remaining = self.tail_remaining;
        voice.effect_tail = self.effect_tail;
        voice.compensation_tail = self.compensation_tail;
        voice.routing_epoch = self.routing_epoch;
        voice.transition_out = self.transition_out;
        voice.sounded = self.sounded;
        voice.cut = self.cut;
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedReverbSends {
    pub level: f32,
    pub sends: [Option<VoiceSend>; MAX_REVERB_BUSES],
    pub fades: [RecordedFade; MAX_REVERB_BUSES],
    pub fade_seconds: [f32; MAX_REVERB_BUSES],
    pub drain_frames: [Option<u32>; MAX_REVERB_BUSES],
}

impl RecordedReverbSends {
    pub(super) fn capture(reverb: &ReverbSends) -> Option<Self> {
        let mut fades = [None; MAX_REVERB_BUSES];
        for (saved, fade) in fades.iter_mut().zip(&reverb.fades) {
            *saved = Some(RecordedFade::capture(fade)?);
        }
        Some(Self {
            level: reverb.level,
            sends: reverb.sends,
            fades: fades.map(|fade| fade.expect("captured fade")),
            fade_seconds: reverb.fade_seconds,
            drain_frames: reverb.drain_frames,
        })
    }
    pub(super) fn validate(&self) -> Result<(), AudioError> {
        if !self.level.is_finite()
            || self.level < 0.0
            || self
                .sends
                .iter()
                .flatten()
                .any(|send| !send.level.is_finite() || send.level < 0.0 || send.tap != AudioSendTap::PostFader)
            || self
                .fade_seconds
                .iter()
                .any(|seconds| !seconds.is_finite() || !(0.0..=60.0).contains(seconds))
            || self
                .drain_frames
                .iter()
                .enumerate()
                .any(|(index, frames)| frames.is_some() && self.sends[index].is_none())
        {
            return Err(crate::replay::invalid("invalid recorded reverb sends"));
        }
        for fade in &self.fades {
            fade.validate()?;
            if fade.current < 0.0 || fade.target < 0.0 || fade.start < 0.0 {
                return Err(crate::replay::invalid("invalid recorded reverb fade"));
            }
        }
        Ok(())
    }

    pub(super) fn prepare(self) -> ReverbSends {
        ReverbSends {
            level: self.level,
            sends: self.sends,
            fades: self.fades.map(RecordedFade::prepare),
            fade_seconds: self.fade_seconds,
            drain_frames: self.drain_frames,
        }
    }
}
