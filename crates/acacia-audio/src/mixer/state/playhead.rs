use super::*;
use crate::voice::fade::FadeShape;

/// Gain ramp on either side of a seek. Two milliseconds keeps the jump
/// inaudible on sustained material and costs less latency than one small
/// render block.
const SEEK_RAMP_SECONDS: f64 = 0.002;

#[derive(Debug, Clone, Copy)]
pub(crate) struct PendingSeek {
    pub frame: u64,
    pub at: u64,
}

pub(super) fn seek_ramp_frames(sample_rate: u32) -> u32 {
    (SEEK_RAMP_SECONDS * f64::from(sample_rate))
        .round()
        .max(1.0) as u32
}

impl ActiveVoice {
    /// Move the cursor of a buffered voice. A looping voice wraps into its
    /// region; a non-looping voice at or past the end finishes on the next
    /// render.
    pub(super) fn seek_to(&mut self, mut frame: u64) {
        let channels = u64::from(self.clip_channels);
        let VoiceSampleSource::Buffer(clip_data) = &self.sample_source else {
            return;
        };
        if channels == 0 {
            return;
        }
        let total_frames = clip_data.len() as u64 / channels;
        if self.looping {
            let (start, end) = self.loop_bounds(total_frames);
            if frame >= end && end > start {
                frame = start + (frame - start) % (end - start);
            }
        } else {
            frame = frame.min(total_frames);
        }
        self.playback_position = frame.saturating_mul(channels);
        self.resample_phase = 0.0;
        self.resample_history.clear();
        if let Some(monitor) = &self.monitor {
            monitor.rebase(frame as f64 / f64::from(self.clip_sample_rate));
        }
    }

    /// Replace the loop settings of a buffered voice. A region outside the
    /// clip leaves the voice unchanged.
    pub(super) fn set_loop(&mut self, looping: bool, loop_region: Option<std::ops::Range<u64>>) {
        let channels = usize::from(self.clip_channels);
        let VoiceSampleSource::Buffer(clip_data) = &self.sample_source else {
            return;
        };
        if channels == 0 {
            return;
        }
        let total_frames = (clip_data.len() / channels) as u64;
        if loop_region
            .as_ref()
            .is_some_and(|region| region.start >= region.end || region.end > total_frames)
        {
            return;
        }
        self.looping = looping;
        self.loop_region = loop_region;
    }

    fn loop_bounds(&self, total_frames: u64) -> (u64, u64) {
        self.loop_region
            .as_ref()
            .map_or((0, total_frames), |region| (region.start, region.end))
    }
}

impl MixerEngine {
    /// Start the ramp down now and jump once it reaches silence. A second
    /// seek before the jump only replaces the target frame.
    pub(super) fn queue_seek(&mut self, voice_id: VoiceId, frame: u64) {
        if let Some(scheduled) = self.scheduled_voices.get_mut(&voice_id) {
            scheduled.voice.seek_to(frame);
            return;
        }
        let ramp = seek_ramp_frames(self.output_sample_rate);
        let now = self.clock.current_samples();
        let Some(voice) = self.active_voices.get_mut(&voice_id) else {
            return;
        };
        let at = voice
            .pending_seek
            .map_or(now.saturating_add(u64::from(ramp)), |pending| pending.at);
        if voice.pending_seek.is_none() {
            voice.seek_ramp =
                FadeState::new_transition(voice.seek_ramp.current, 0.0, ramp, FadeShape::Linear);
        }
        voice.pending_seek = Some(PendingSeek { frame, at });
    }

    /// The next DSP sample at which a voice jumps, so the render splits its
    /// block there.
    pub(super) fn next_transport_sample(&self) -> Option<u64> {
        self.active_voices
            .slots()
            .iter()
            .flatten()
            .filter_map(|voice| voice.pending_seek.map(|pending| pending.at))
            .min()
    }

    pub(super) fn apply_transport_at(&mut self, sample: u64) {
        let ramp = seek_ramp_frames(self.output_sample_rate);
        for voice in self.active_voices.slots_mut().iter_mut().flatten() {
            let Some(pending) = voice.pending_seek.filter(|pending| pending.at <= sample) else {
                continue;
            };
            voice.pending_seek = None;
            voice.seek_to(pending.frame);
            voice.seek_ramp = FadeState::new_fade_in(ramp, FadeShape::Linear);
        }
    }
}
