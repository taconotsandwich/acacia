use super::*;
use acacia_audio_effects::DspSnapshotError;
test_access! {

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub(crate) struct PcmWriterCheckpoint {
    channels: usize,
    device_frames: u64,
    captured: u64,
    last_source_frame: Option<u64>,
    dsp_sample: u64,
    overflow_frames: u64,
    overflows: u64,
    discontinuous: bool,
}
}

impl CaptureWriter {
    pub(crate) fn pcm_checkpoint(&self) -> Result<PcmWriterCheckpoint, DspSnapshotError> {
        if self.subscriptions.is_some() || self.shared.monitoring.load(Ordering::Acquire) {
            return Err(DspSnapshotError::Unsupported);
        }
        Ok(PcmWriterCheckpoint {
            channels: self.channels,
            device_frames: self.device_frames,
            captured: self.captured,
            last_source_frame: self.last_source_frame,
            dsp_sample: self.shared.stamp.dsp_sample.load(Ordering::Relaxed),
            overflow_frames: self.shared.overflow_frames.load(Ordering::Relaxed),
            overflows: self.shared.overflows.load(Ordering::Relaxed),
            discontinuous: self.shared.discontinuous.load(Ordering::Acquire),
        })
    }

    pub(crate) fn restore_pcm_checkpoint(
        &mut self,
        state: PcmWriterCheckpoint,
    ) -> Result<(), DspSnapshotError> {
        if self.channels != state.channels
            || state.captured > state.device_frames
            || (state.captured == 0) != state.last_source_frame.is_none()
            || self.subscriptions.is_some()
            || self.shared.monitoring.load(Ordering::Acquire)
            || self.device_frames != 0
            || self.captured != 0
            || self.producer.slots() != self.producer.buffer().capacity()
            || self.blocks.slots() != self.blocks.buffer().capacity()
        {
            return Err(DspSnapshotError::InvalidState);
        }
        self.device_frames = state.device_frames;
        self.captured = state.captured;
        self.last_source_frame = state.last_source_frame;
        self.shared.stamp.store(state.captured, state.dsp_sample);
        self.shared
            .overflow_frames
            .store(state.overflow_frames, Ordering::Relaxed);
        self.shared
            .overflows
            .store(state.overflows, Ordering::Relaxed);
        self.shared
            .discontinuous
            .store(state.discontinuous, Ordering::Release);
        // Earlier PCM stays outside the replay interval. Seed its first read
        // with the preceding accepted endpoint so an intervening gap survives.
        self.shared
            .replay_source_frame
            .store(state.last_source_frame.unwrap_or(0), Ordering::Relaxed);
        self.shared
            .replay_has_source_frame
            .store(state.last_source_frame.is_some(), Ordering::Release);
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../tests/input/ring/checkpoint.rs"]
mod tests;
