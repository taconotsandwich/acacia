use super::*;
test_access! {

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub(in crate::pcm) struct Checkpoint {
    next_frame: Option<u64>,
    written_frames: u64,
    paused: bool,
    limit_reached: bool,
    dropped_frames: u64,
    discontinuities: u64,
}
}

impl Writer {
    pub(in crate::pcm) fn checkpoint(&self) -> Checkpoint {
        Checkpoint {
            next_frame: self.next_frame,
            written_frames: self.written_frames,
            paused: self.progress.paused.load(Ordering::Acquire),
            limit_reached: self.progress.limit_reached.load(Ordering::Acquire),
            dropped_frames: self.progress.dropped_frames.load(Ordering::Relaxed),
            discontinuities: self.progress.discontinuities.load(Ordering::Relaxed),
        }
    }

    pub(in crate::pcm) fn restore_checkpoint(
        &mut self,
        state: Checkpoint,
        finished: bool,
    ) -> Result<(), acacia_audio_effects::DspSnapshotError> {
        if (state.limit_reached && !finished)
            || state.written_frames > u64::from(self.max_frames)
            || state.limit_reached != (state.written_frames == u64::from(self.max_frames))
            || self.producer.slots() != self.producer.buffer().capacity()
        {
            return Err(acacia_audio_effects::DspSnapshotError::InvalidState);
        }
        self.next_frame = state.next_frame;
        self.written_frames = state.written_frames;
        self.progress.paused.store(state.paused, Ordering::Release);
        self.progress
            .limit_reached
            .store(state.limit_reached, Ordering::Release);
        self.progress
            .dropped_frames
            .store(state.dropped_frames, Ordering::Relaxed);
        self.progress
            .discontinuities
            .store(state.discontinuities, Ordering::Relaxed);
        Ok(())
    }
}
