use super::*;
use crate::PlaybackState;
use crate::mixer::reclaim::Reclaim;
use crate::voice::fade::{Fade, FadeShape};

/// A stop waiting for its sample on the output clock.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PendingStop {
    pub at: u64,
    pub fade: Fade,
}

impl ActiveVoice {
    /// Fade out from the current gain and finish once silent.
    fn begin_stop(&mut self, duration: u32, shape: FadeShape, sample: u64) {
        if let Some(group) = &self.group_start {
            group.cancel();
        }
        self.pending_stop = None;
        self.fade = FadeState::new_transition(self.fade.current, 0.0, duration, shape);
        self.state = VoiceState::Stopping;
        self.report(PlaybackState::Stopping, sample);
    }
}

impl MixerEngine {
    /// Stop `voice_id` now. A scheduled voice never starts; an active one
    /// fades out over `fade`, or leaves at once without one.
    pub(super) fn stop_voice(&mut self, voice_id: VoiceId, fade: Fade, sample: u64) {
        if self.stop_transition(voice_id, fade, sample) {
            return;
        }
        if let Some(scheduled) = self.scheduled_voices.take(&voice_id) {
            scheduled.voice.report(PlaybackState::Stopped, sample);
            self.reclaimer.defer(Reclaim::Voice(scheduled.voice));
        }
        let duration = fade.duration_samples(self.output_sample_rate);
        if duration == 0 {
            if let Some(voice) = self.active_voices.take(&voice_id) {
                voice.report(PlaybackState::Stopped, sample);
                self.reclaimer.defer(Reclaim::Voice(voice));
            }
        } else if let Some(voice) = self.active_voices.get_mut(&voice_id) {
            voice.begin_stop(duration, fade.shape, sample);
        }
    }

    /// Stop `voice_id` when the clock reaches `at`. A sample already passed
    /// stops now, and one at or before a scheduled start cancels the voice,
    /// since nothing would play before the stop.
    pub(super) fn stop_voice_at(&mut self, voice_id: VoiceId, at: u64, fade: Fade) {
        let now = self.clock.current_samples();
        let start = self
            .scheduled_voices
            .get_mut(&voice_id)
            .map_or(now, |scheduled| scheduled.dsp_sample);
        if at <= start {
            self.stop_voice(voice_id, fade, now);
            return;
        }
        if let Some(voice) = self.voice_mut(&voice_id) {
            voice.pending_stop = Some(PendingStop { at, fade });
        }
    }

    /// The next sample at which a pending stop lands, so the render splits
    /// its block there. Scheduled voices count too: their stop may fall
    /// inside the block that starts them.
    pub(super) fn next_stop_sample(&self) -> Option<u64> {
        let active = self.active_voices.slots().iter().flatten();
        let scheduled = self
            .scheduled_voices
            .slots()
            .iter()
            .flatten()
            .map(|scheduled| &scheduled.voice);
        active
            .chain(scheduled)
            .filter_map(|voice| voice.pending_stop.map(|pending| pending.at))
            .min()
    }

    pub(super) fn apply_stops_at(&mut self, sample: u64) {
        let rate = self.output_sample_rate;
        let reclaimer = &mut self.reclaimer;
        let mut removed = 0;
        for slot in self.active_voices.slots_mut() {
            let Some(pending) = slot
                .as_ref()
                .and_then(|voice| voice.pending_stop)
                .filter(|pending| pending.at <= sample)
            else {
                continue;
            };
            let duration = pending.fade.duration_samples(rate);
            if duration == 0 {
                let voice = slot.take().expect("a due stop belongs to a voice");
                voice.report(PlaybackState::Stopped, sample);
                reclaimer.defer(Reclaim::Voice(voice));
                removed += 1;
            } else if let Some(voice) = slot.as_mut() {
                voice.begin_stop(duration, pending.fade.shape, sample);
            }
        }
        self.active_voices.record_removed_slots(removed);
    }
}
