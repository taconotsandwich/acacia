use std::ops::Range;

use super::play::validate_non_negative;
use super::{AudioState, TrackedVoice};
use crate::command::AudioCommand;
use crate::{AudioError, VoiceId};

const LOOP_REGION_REASON: &str = "must be a non-empty source-frame range within the clip";

impl AudioState {
    /// Move a playing voice to `seconds` from the start of its clip. The mixer
    /// applies the jump behind a short gain ramp so it does not click.
    pub fn seek(&mut self, voice_id: VoiceId, seconds: f32) -> Result<(), AudioError> {
        validate_non_negative(seconds, "seconds")?;
        let tracked = self.tracked(voice_id)?;
        let (sample_rate, clip_frames) = (tracked.clip_sample_rate, tracked.clip_frames);
        let frame = (f64::from(seconds) * f64::from(sample_rate)).min(u64::MAX as f64) as u64;
        if frame > clip_frames {
            return Err(AudioError::SeekOutOfRange {
                requested: frame,
                total: clip_frames,
            });
        }
        self.send_control(AudioCommand::SeekVoice { voice_id, frame })?;
        if let Some(voice) = self.find_voice_mut(voice_id) {
            voice.playback_position = frame;
        }
        Ok(())
    }

    /// Loop `region` (source frames) from now on, or stop looping with `None`.
    /// A voice before the region plays into it and loops once it arrives.
    pub fn set_loop_region(
        &mut self,
        voice_id: VoiceId,
        region: Option<Range<u64>>,
    ) -> Result<(), AudioError> {
        let clip_frames = self.tracked(voice_id)?.clip_frames;
        if region
            .as_ref()
            .is_some_and(|region| region.start >= region.end || region.end > clip_frames)
        {
            return Err(AudioError::InvalidParameter {
                name: "loop region",
                reason: LOOP_REGION_REASON,
            });
        }
        let looping = region.is_some();
        self.send_control(AudioCommand::SetVoiceLoop {
            voice_id,
            looping,
            loop_region: region.clone(),
        })?;
        if let Some(tracked) = self.tracked_voices.get_mut(&voice_id) {
            tracked.looping = looping;
            tracked.loop_region = region;
        }
        Ok(())
    }

    /// Turn looping on or off while keeping the current region.
    pub fn set_looping(&mut self, voice_id: VoiceId, looping: bool) -> Result<(), AudioError> {
        let loop_region = self.tracked(voice_id)?.loop_region.clone();
        self.send_control(AudioCommand::SetVoiceLoop {
            voice_id,
            looping,
            loop_region,
        })?;
        if let Some(tracked) = self.tracked_voices.get_mut(&voice_id) {
            tracked.looping = looping;
        }
        Ok(())
    }

    pub fn voice_looping(&self, voice_id: VoiceId) -> bool {
        self.tracked_voices
            .get(&voice_id)
            .is_some_and(|tracked| tracked.looping)
    }

    pub fn voice_loop_region(&self, voice_id: VoiceId) -> Option<Range<u64>> {
        self.tracked_voices
            .get(&voice_id)
            .and_then(|tracked| tracked.loop_region.clone())
    }

    fn tracked(&self, voice_id: VoiceId) -> Result<&TrackedVoice, AudioError> {
        let tracked = self
            .tracked_voices
            .get(&voice_id)
            .ok_or(AudioError::InvalidParameter {
                name: "voice",
                reason: "is not playing",
            })?;
        if tracked.streamed {
            return Err(AudioError::InvalidParameter {
                name: "voice",
                reason: "streamed voices cannot change their playhead yet",
            });
        }
        Ok(tracked)
    }
}

#[cfg(test)]
#[path = "../tests/state_playhead.rs"]
mod tests;
