use super::*;
use acacia_audio_clock::FadeInternal;
use acacia_audio_clock::clock::deadline::ScheduledTimeInternal;
use acacia_audio_core::AudioRenderState;
use acacia_audio_effects::CurveShape;

use crate::mixer::reclaim::Reclaim;

use acacia_audio_clock::AudioFade;

/// How long the sound of a plain stop takes to reach silence, so that it does
/// not click.
const CUT_SECONDS: f32 = 0.005;

/// A stop waiting for its sample on the output clock.
#[derive(Debug)]
pub struct PendingStop {
    pub at: acacia_audio_clock::AudioScheduledTime,
    pub fade: AudioFade,
    pub started: bool,
}

impl ActiveVoice {
    /// Whether its sound reaches the output now.
    fn heard(&self) -> bool {
        self.sounded
            && self.physical_slot.is_some()
            && self.state != AudioPlaybackState::Paused
            && self.fade.current > 0.0
    }

    /// Fade out from the current gain and finish once silent.
    fn begin_stop(&mut self, duration: u32, shape: CurveShape, sample: u64) {
        if let Some(group) = &self.group_start {
            group.cancel();
        }
        // Keep owned deadlines until voice reclamation; never free them here.
        if let Some(pending) = &mut self.pending_stop {
            pending.started = true;
        }
        self.fade = FadeState::new_transition(self.fade.current, 0.0, duration, shape);
        self.state = AudioPlaybackState::Stopping;
        self.report(AudioRenderState::Stopping, sample);
    }
}

impl MixerEngine {
    pub(in crate::mixer::state) fn evict_voice(&mut self, id: AudioVoiceId, sample: u64) {
        if let Some(voice) = self.voice_mut(&id) {
            voice.report(AudioRenderState::Evicted, sample);
        }
        self.stop_voice(id, AudioFade::IMMEDIATE, sample);
    }

    /// Stop `voice_id` because a game asked for it. Without a fade the voice
    /// has stopped at once for everyone who asks, and what is heard of it ramps
    /// to silence.
    pub(super) fn request_stop(&mut self, voice_id: AudioVoiceId, fade: AudioFade, sample: u64) {
        if fade.duration_samples(self.output_sample_rate) == 0 {
            let group = self.transitions.iter().flatten().find(|group| group.contains(voice_id));
            let ids = group
                .filter(|group| !group.stopping && !group.progress.cancellation_won())
                .map_or(std::slice::from_ref(&voice_id), |group| &group.old);
            let frames = AudioFade::linear(CUT_SECONDS).duration_samples(self.output_sample_rate);
            for id in ids {
                if let Some(voice) = self.active_voices.get_mut(id)
                    && !voice.cut
                    && voice.heard()
                    && !self.graph.paused(voice.bus)
                {
                    voice.begin_stop(frames, CurveShape::Linear, sample);
                    voice.report(AudioRenderState::Stopped, sample);
                    voice.cut = true;
                }
            }
        }
        self.stop_voice(voice_id, fade, sample);
    }

    /// Stop `voice_id` on `sample`. A scheduled voice never starts; an active one
    /// fades out over `fade`, or leaves at once without one.
    pub(super) fn stop_voice(&mut self, voice_id: AudioVoiceId, fade: AudioFade, sample: u64) {
        if self.stop_transition(voice_id, fade, sample) {
            return;
        }
        if let Some(scheduled) = self.scheduled_voices.take(&voice_id) {
            scheduled.voice.report(AudioRenderState::Stopped, sample);
            self.reclaimer.defer(Reclaim::Voice(scheduled.voice));
        }
        if self.active_voices.get(&voice_id).is_some_and(|voice| voice.cut) {
            return;
        }
        let duration = fade.duration_samples(self.output_sample_rate);
        if duration == 0
            || self
                .active_voices
                .get(&voice_id)
                .is_some_and(|voice| voice.preset_pending)
        {
            if let Some(voice) = self.active_voices.take(&voice_id) {
                voice.report(AudioRenderState::Stopped, sample);
                self.reclaimer.defer(Reclaim::Voice(voice));
            }
        } else if let Some(voice) = self.active_voices.get_mut(&voice_id) {
            voice.begin_stop(duration, fade.shape, sample);
        }
    }

    /// Stop `voice_id` when the clock reaches `at`. A sample already passed
    /// stops now. Fixed stops at/before fixed starts cancel immediately;
    /// musical deadlines remain pending because tempo can change their order.
    pub(super) fn stop_voice_at(
        &mut self,
        voice_id: AudioVoiceId,
        at: acacia_audio_clock::AudioScheduledTime,
        fade: AudioFade,
    ) {
        let now = self.clock.current_samples();
        let fixed_start =
            self.scheduled_voices
                .get_mut(&voice_id)
                .and_then(|scheduled| match scheduled.voice.start_at.as_ref() {
                    Some(acacia_audio_clock::AudioScheduledTime::DspSample(sample)) => Some(*sample),
                    _ => None,
                });
        let fixed_cancel = matches!(&at, acacia_audio_clock::AudioScheduledTime::DspSample(_))
            && fixed_start.is_some_and(|start| at.deadline_sample() <= start);
        if at.deadline_sample() <= now || fixed_cancel {
            if self.voice_mut(&voice_id).is_some() {
                at.trigger();
            }
            self.retire_stop(voice_id, at, fade);
            self.stop_voice(voice_id, fade, now);
            return;
        }
        if let Some(voice) = self.voice_mut(&voice_id) {
            if let Some(previous) = voice.pending_stop.replace(PendingStop {
                at,
                fade,
                started: false,
            }) {
                self.retire_stop(voice_id, previous.at, previous.fade);
            }
        } else {
            self.retire_stop(voice_id, at, fade);
        }
    }

    fn retire_stop(&mut self, voice_id: AudioVoiceId, at: acacia_audio_clock::AudioScheduledTime, fade: AudioFade) {
        if matches!(&at, acacia_audio_clock::AudioScheduledTime::Musical(_)) {
            self.reclaimer.defer(Reclaim::Command(crate::AudioCommand::StopVoiceAt {
                voice_id,
                at,
                fade,
            }));
        }
    }

    /// The next sample at which a pending stop lands, so the render splits
    /// its block there. Scheduled voices count too: their stop may fall
    /// inside the block that starts them.
    pub(super) fn next_stop_sample(&self, now: u64) -> Option<u64> {
        let active = self.active_voices.slots().iter().flatten();
        let scheduled = self
            .scheduled_voices
            .slots()
            .iter()
            .flatten()
            .map(|scheduled| &scheduled.voice);
        active
            .chain(scheduled)
            .filter_map(|voice| {
                voice
                    .pending_stop
                    .as_ref()
                    .filter(|pending| !pending.started)
                    .map(|pending| pending.at.deadline_sample())
            })
            .filter(|sample| *sample > now)
            .min()
    }

    pub(super) fn apply_stops_at(&mut self, sample: u64) {
        while let Some(scheduled) = self.scheduled_voices.take_next_stopped(sample) {
            if let Some(stop) = &scheduled.voice.pending_stop {
                stop.at.trigger();
            }
            scheduled.voice.report(AudioRenderState::Stopped, sample);
            self.reclaimer.defer(Reclaim::Voice(scheduled.voice));
        }
        let rate = self.output_sample_rate;
        let reclaimer = &mut self.reclaimer;
        let mut removed = 0;
        for slot in self.active_voices.slots_mut() {
            let Some(pending) = slot
                .as_ref()
                .and_then(|voice| voice.pending_stop.as_ref())
                .filter(|pending| !pending.started && pending.at.deadline_sample() <= sample)
            else {
                continue;
            };
            pending.at.trigger();
            let fade = pending.fade;
            let duration = fade.duration_samples(rate);
            if duration == 0 || slot.as_ref().is_some_and(|voice| voice.preset_pending) {
                let voice = slot.take().expect("a due stop belongs to a voice");
                voice.report(AudioRenderState::Stopped, sample);
                reclaimer.defer(Reclaim::Voice(voice));
                removed += 1;
            } else if let Some(voice) = slot.as_mut() {
                voice.begin_stop(duration, fade.shape, sample);
            }
        }
        self.active_voices.record_removed_slots(removed);
    }
}

#[cfg(test)]
#[path = "../../tests/mixer/state/stop.rs"]
mod tests;
