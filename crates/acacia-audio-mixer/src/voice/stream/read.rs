use super::*;

impl StreamingVoiceSource {
    pub(super) fn drift_source_rate_inner(
        &mut self,
        source_rate: f64,
        frames: usize,
        output_rate: u32,
        dsp_sample: u64,
        max_rate: f64,
    ) -> f64 {
        let Some(meter) = &self.ring.drift else {
            return source_rate;
        };
        let queued = self
            .ring
            .buffered_frames()
            .saturating_add(self.decoded_frames);
        let correction = if self.input_ended
            || self.ring.ended_generation.load(Ordering::Acquire) == self.generation
        {
            f64::from(meter.read().correction_ppm)
        } else {
            self.drift
                .as_mut()
                .expect("adaptive stream owns its controller")
                .update(
                    meter,
                    queued,
                    self.ring.sample_rate,
                    frames,
                    output_rate,
                    dsp_sample,
                )
        };
        let adjusted = (source_rate * (1.0 + correction / 1_000_000.0)).clamp(1.0, max_rate);
        meter.publish(
            ((adjusted / source_rate - 1.0) * 1_000_000.0) as f32,
            queued,
        );
        adjusted
    }

    pub(crate) fn sample_rate(&self) -> u32 {
        self.ring.sample_rate
    }

    pub(crate) fn channels(&self) -> u16 {
        self.ring.channels
    }

    /// Whether the producer has queued enough frames to start playback.
    pub(super) fn is_primed_inner(&self) -> bool {
        self.refill_manual(1);
        self.restart.is_some() || self.ring.primed.load(Ordering::Acquire)
    }

    pub(super) fn synchronize_resample_generation_inner(&mut self) -> Option<bool> {
        self.refill_manual(1);
        if self.restart.is_some() {
            self.synchronize_restart();
            return Some(false);
        }
        if !self.ring.primed.load(Ordering::Acquire) {
            return None;
        }
        let control_before = self.ring.control.load(Ordering::Acquire);
        if control_before & CONTROL_FLAGS != 0 {
            return None;
        }
        let generation = control_before & GENERATION_MASK;
        let read_position = self.ring.flush_position.load(Ordering::Acquire);
        let control_after = self.ring.control.load(Ordering::Acquire);
        if control_before != control_after || control_after & CONTROL_FLAGS != 0 {
            return None;
        }
        let changed = generation != self.generation;
        if changed {
            self.generation = generation;
            self.read_position = read_position;
            self.decoded_frames = 0;
            self.input_ended = false;
            self.underrun_phase = 0.0;
            if let Some(drift) = &mut self.drift {
                **drift = DriftController::default();
            }
        }
        Some(changed)
    }

    pub(super) fn pull_resample_input_inner(&mut self, requested_frames: usize) -> StreamingRead {
        if self.restart.is_some() {
            return self.pull_restart_input(requested_frames);
        }
        let requested_frames =
            requested_frames.min(self.decoded.len() / usize::from(self.ring.channels));
        let missing_frames = requested_frames.saturating_sub(self.decoded_frames);
        let frames_to_pull = if self.input_ended { 0 } else { missing_frames };
        let channels = usize::from(self.ring.channels);
        let start_sample = self.decoded_frames * channels;
        let stored_samples = frames_to_pull * channels;
        // Taking the buffer splits its borrow from `self`; an empty boxed
        // slice neither allocates nor frees.
        let mut decoded = std::mem::take(&mut self.decoded);
        let read = self.read_interleaved_inner(
            &mut decoded[start_sample..start_sample + stored_samples],
            frames_to_pull,
            true,
            false,
            || {},
        );
        self.decoded = decoded;
        if read.status == StreamingReadStatus::Flushed || read.generation_changed {
            self.decoded_frames = 0;
            self.input_ended = false;
            self.underrun_phase = 0.0;
            if let Some(drift) = &mut self.drift {
                **drift = DriftController::default();
            }
            return StreamingRead::flushed(true);
        }

        self.decoded_frames = self.decoded_frames.saturating_add(read.frames_read);
        self.input_ended |= read.status == StreamingReadStatus::Ended;
        StreamingRead {
            frames_read: read.frames_read,
            status: if self.input_ended {
                StreamingReadStatus::Ended
            } else {
                StreamingReadStatus::Running
            },
            generation_changed: false,
        }
    }
    test_access! {

        pub(crate) fn resample_input(&self) -> &[f32] {
            let samples = self.decoded_frames * usize::from(self.ring.channels);
            &self.decoded[..samples]
        }
    }

    test_access! {

        pub(crate) fn discard_resample_input(&mut self, frames: usize) {
            let frames = frames.min(self.decoded_frames);
            let channels = usize::from(self.ring.channels);
            let discarded_samples = frames * channels;
            let retained_samples = self.decoded_frames * channels;
            self.decoded
                .copy_within(discarded_samples..retained_samples, 0);
            self.decoded_frames -= frames;
            self.commit_consumed_frames(frames);
        }
    }

    test_access! {

        pub(crate) fn resample_input_drained(&self) -> bool {
            self.input_ended && self.decoded_frames == 0
        }
    }

    pub(crate) fn record_resample_underrun(
        &mut self,
        missing_output_frames: usize,
        src_rate: f64,
        dst_rate: u32,
    ) {
        if !self.is_primed()
            || self.input_ended
            || missing_output_frames == 0
            || src_rate <= 0.0
            || dst_rate == 0
        {
            return;
        }
        let missing_source_frames =
            self.underrun_phase + missing_output_frames as f64 * src_rate / dst_rate as f64;
        let whole_frames = missing_source_frames.floor() as u64;
        self.underrun_phase = missing_source_frames - whole_frames as f64;
        self.ring
            .underrun_frames
            .fetch_add(whole_frames, Ordering::Relaxed);
    }
    test_access! {

        #[cfg(any(test,feature="test-support"))]
        pub(crate) fn read_interleaved(
            &mut self,
            output: &mut [f32],
            requested_frames: usize,
        ) -> StreamingRead {
            self.read_interleaved_inner(output, requested_frames, false, true, || {})
        }
    }

    test_access! {

        #[cfg(any(test,feature="test-support"))]
        pub(crate) fn read_interleaved_with_test_hook(
            &mut self,
            output: &mut [f32],
            requested_frames: usize,
            after_first_frame: impl FnOnce(),
        ) -> StreamingRead {
            self.read_interleaved_inner(output, requested_frames, false, true, after_first_frame)
        }
    }

    pub(super) fn read_interleaved_inner(
        &mut self,
        output: &mut [f32],
        requested_frames: usize,
        stop_on_generation_change: bool,
        commit_on_read: bool,
        after_first_frame: impl FnOnce(),
    ) -> StreamingRead {
        if self.manual_decoder() {
            self.read_manual(
                output,
                requested_frames,
                stop_on_generation_change,
                commit_on_read,
                after_first_frame,
            )
        } else {
            self.read_interleaved_once(
                output,
                requested_frames,
                stop_on_generation_change,
                commit_on_read,
                after_first_frame,
            )
        }
    }

    pub(super) fn read_interleaved_once(
        &mut self,
        output: &mut [f32],
        requested_frames: usize,
        stop_on_generation_change: bool,
        commit_on_read: bool,
        after_first_frame: impl FnOnce(),
    ) -> StreamingRead {
        output.fill(0.0);

        if !self.ring.primed.load(Ordering::Acquire) {
            return StreamingRead::flushed(false);
        }

        let channels = usize::from(self.ring.channels);
        let stored_frames = (output.len() / channels).min(requested_frames);
        let control = self.ring.control.load(Ordering::Acquire);
        if control & CONTROL_FLAGS != 0 {
            return StreamingRead::flushed(true);
        }

        let active_control = control | CONTROL_ACTIVE;
        if self
            .ring
            .control
            .compare_exchange(control, active_control, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return StreamingRead::flushed(true);
        }
        // Acquire the current generation before the buffer handoff: a flush
        // after publication may already have advanced beyond the old buffer.
        resize::adopt_buffer(&self.ring, &mut self.buffer);
        let active_read = ActiveRead::new(&self.ring.control);

        let generation = control & GENERATION_MASK;
        let generation_changed = generation != self.generation;
        if generation_changed {
            self.generation = generation;
            self.read_position = self.ring.flush_position.load(Ordering::Acquire);
            if stop_on_generation_change {
                let _ = active_read.finish();
                return StreamingRead::flushed(true);
            }
        }

        let published_write = self.buffer.write_position.load(Ordering::Acquire);
        let available_frames = self
            .buffer
            .queued_frames(self.read_position, published_write)
            .min(stored_frames);

        let mut after_first_frame = Some(after_first_frame);
        for frame in 0..available_frames {
            let ring_start = self
                .buffer
                .slot_start(self.read_position.wrapping_add(frame as u64));
            let output_start = frame * channels;
            for channel in 0..channels {
                // The Acquire load published this frame and the active control
                // bit keeps a flush from reclaiming it during the copy.
                output[output_start + channel] =
                    f32::from_bits(self.buffer.slots[ring_start + channel].load(Ordering::Relaxed));
            }
            if let Some(after_first_frame) = after_first_frame.take() {
                after_first_frame();
            }
        }

        let new_read_position = self.read_position.wrapping_add(available_frames as u64);
        self.ring
            .read_position
            .store(new_read_position, Ordering::Release);
        let ended = self.ring.ended_generation.load(Ordering::Acquire) == generation
            && new_read_position == self.ring.write_position.load(Ordering::Acquire);
        if commit_on_read {
            self.ring
                .consumed_frames
                .fetch_add(available_frames as u64, Ordering::Relaxed);
        }
        let previous_control = active_read.finish();

        if previous_control != active_control {
            output.fill(0.0);
            return StreamingRead::flushed(true);
        }

        self.read_position = new_read_position;
        let missing_frames = requested_frames.saturating_sub(available_frames);
        if commit_on_read && missing_frames > 0 && !ended {
            self.ring
                .underrun_frames
                .fetch_add(missing_frames as u64, Ordering::Relaxed);
        }
        if ended {
            self.ring
                .consumer_ended_generation
                .store(generation, Ordering::Release);
        }

        StreamingRead {
            frames_read: available_frames,
            status: if ended {
                StreamingReadStatus::Ended
            } else {
                StreamingReadStatus::Running
            },
            generation_changed,
        }
    }

    fn commit_consumed_frames(&self, frames: usize) {
        if frames == 0 {
            return;
        }

        let control = self.ring.control.load(Ordering::Acquire);
        if control & CONTROL_FLAGS != 0 || control & GENERATION_MASK != self.generation {
            return;
        }
        let active_control = control | CONTROL_ACTIVE;
        if self
            .ring
            .control
            .compare_exchange(control, active_control, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return;
        }
        let active_read = ActiveRead::new(&self.ring.control);
        self.ring
            .consumed_frames
            .fetch_add(frames as u64, Ordering::Relaxed);
        let _ = active_read.finish();
    }
}
