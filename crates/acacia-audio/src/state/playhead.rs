use std::ops::Range;
use std::sync::Arc;

use super::play::validate_non_negative;
use super::{AudioState, TrackedVoice};
use crate::command::AudioCommand;
use crate::stream::source::StreamSource;
use crate::stream::worker::StreamOpen;
use crate::{AudioClip, AudioClipData, AudioError, VoiceId};

const LOOP_REGION_REASON: &str = "must be a non-empty source-frame range within the clip";

impl TrackedVoice {
    /// The clip behind the voice. A live stream has none to seek or loop.
    fn clip(&self) -> Result<&AudioClip, AudioError> {
        self.clip.as_ref().ok_or(AudioError::InvalidParameter {
            name: "voice",
            reason: "plays a live stream",
        })
    }

    fn streamed(&self) -> bool {
        self.clip
            .as_ref()
            .is_some_and(|clip| matches!(clip.data, AudioClipData::Streaming { .. }))
    }

    /// The clip frame the mixer last reported for this voice.
    fn current_frame(&self, clip: &AudioClip) -> u64 {
        frame_at(clip, self.monitor.position_seconds().max(0.0)).min(clip.frames)
    }

    /// Whether a stream needs a new decoder for these loop settings. Turning
    /// looping off keeps the open ring and plays on into the outro.
    fn stream_loop_reopens(&self, looping: bool, region: &Option<Range<u64>>) -> bool {
        if looping {
            !(self.looping && *region == self.loop_region)
        } else {
            region.is_some() && *region != self.loop_region
        }
    }
}

impl AudioState {
    /// Move a playing voice to `seconds` from the start of its clip. The mixer
    /// applies the jump behind a short gain ramp so it does not click. A
    /// streamed voice decodes again from the new position first.
    pub fn seek(&mut self, voice_id: VoiceId, seconds: f32) -> Result<(), AudioError> {
        validate_non_negative(seconds, "seconds")?;
        let tracked = self.tracked(voice_id)?;
        let clip = tracked.clip()?;
        let frame = frame_at(clip, f64::from(seconds));
        if frame > clip.frames {
            return Err(AudioError::SeekOutOfRange {
                requested: frame,
                total: clip.frames,
            });
        }
        if tracked.streamed() {
            let (looping, region) = (tracked.looping, tracked.loop_region.clone());
            self.reopen_stream(voice_id, frame, looping, region)?;
        } else {
            self.send_control(AudioCommand::SeekVoice { voice_id, frame })?;
        }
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
        let clip_frames = self.tracked(voice_id)?.clip()?.frames;
        if region
            .as_ref()
            .is_some_and(|region| region.start >= region.end || region.end > clip_frames)
        {
            return Err(AudioError::InvalidParameter {
                name: "loop region",
                reason: LOOP_REGION_REASON,
            });
        }
        self.apply_loop(voice_id, region.is_some(), region)
    }

    /// Turn looping on or off while keeping the current region.
    pub fn set_looping(&mut self, voice_id: VoiceId, looping: bool) -> Result<(), AudioError> {
        let region = self.tracked(voice_id)?.loop_region.clone();
        self.apply_loop(voice_id, looping, region)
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

    fn apply_loop(
        &mut self,
        voice_id: VoiceId,
        looping: bool,
        region: Option<Range<u64>>,
    ) -> Result<(), AudioError> {
        let tracked = self.tracked(voice_id)?;
        let clip = tracked.clip()?;
        let mut region = region;
        if tracked.streamed() && tracked.stream_loop_reopens(looping, &region) {
            // A stream loops through its decoder, which needs a region.
            if looping && region.is_none() {
                region = Some(0..clip.frames);
            }
            let frame = tracked.current_frame(clip);
            self.reopen_stream(voice_id, frame, looping, region.clone())?;
        } else {
            self.send_control(AudioCommand::SetVoiceLoop {
                voice_id,
                looping,
                loop_region: region.clone(),
            })?;
        }
        if let Some(tracked) = self.tracked_voices.get_mut(&voice_id) {
            tracked.looping = looping;
            tracked.loop_region = region;
        }
        Ok(())
    }

    /// Decode the clip again from `frame` with the given loop and hand the
    /// new stream to the mixer, which swaps it in behind the seek ramp.
    fn reopen_stream(
        &self,
        voice_id: VoiceId,
        frame: u64,
        looping: bool,
        region: Option<Range<u64>>,
    ) -> Result<(), AudioError> {
        let clip = self.tracked(voice_id)?.clip()?;
        let AudioClipData::Streaming {
            path,
            codec,
            encoded,
        } = &clip.data
        else {
            return Ok(());
        };
        let source = match encoded {
            Some(bytes) => StreamSource::Bytes(Arc::clone(bytes)),
            None => StreamSource::Path(path.clone()),
        };
        // A looping voice wraps into its region. A keyed-off voice past its
        // region has left the loop and plays out as a plain stream.
        let (frame, region) = match region {
            Some(region) if frame >= region.end => {
                if looping {
                    let length = region.end - region.start;
                    (region.start + (frame - region.start) % length, Some(region))
                } else {
                    (frame, None)
                }
            }
            region => (frame, region),
        };
        let streams = self.streams.as_ref().ok_or(AudioError::InvalidParameter {
            name: "voice",
            reason: "is not playing",
        })?;
        let (stream, release) = streams.reopen(StreamOpen {
            source,
            codec: *codec,
            source_rate: clip.sample_rate,
            output_rate: self.clock.sample_rate(),
            channels: clip.channels,
            latency_ms: self.runtime_config.stream_ring_ms,
            decode_frames: self.runtime_config.stream_decode_frames,
            start_frame: frame,
            looping,
            loop_region: region.clone(),
            total_frames: clip.frames,
        })?;
        let (start_frame, looping, offset_seconds) = if region.is_some() {
            (frame, looping, 0.0)
        } else {
            (0, false, frame as f64 / f64::from(clip.sample_rate))
        };
        self.send_control(AudioCommand::ReplaceStream {
            voice_id,
            stream,
            release,
            start_frame,
            looping,
            loop_region: region,
            offset_seconds,
        })
    }

    pub(super) fn tracked(&self, voice_id: VoiceId) -> Result<&TrackedVoice, AudioError> {
        self.tracked_voices
            .get(&voice_id)
            .ok_or(AudioError::InvalidParameter {
                name: "voice",
                reason: "is not playing",
            })
    }
}

fn frame_at(clip: &AudioClip, seconds: f64) -> u64 {
    (seconds * f64::from(clip.sample_rate)).min(u64::MAX as f64) as u64
}

#[cfg(test)]
#[path = "../tests/state_playhead.rs"]
mod tests;
