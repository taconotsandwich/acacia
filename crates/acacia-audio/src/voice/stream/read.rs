use super::*;

impl StreamingVoiceSource {
    pub(crate) fn sample_rate(&self) -> u32 {
        self.ring.sample_rate
    }

    pub(crate) fn channels(&self) -> u16 {
        self.ring.channels
    }

    pub(crate) fn synchronize_resample_generation(&mut self) -> Option<bool> {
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
        }
        Some(changed)
    }

    pub(crate) fn pull_resample_input(&mut self, requested_frames: usize) -> StreamingRead {
        let requested_frames = requested_frames.min(self.ring.capacity_frames);
        let missing_frames = requested_frames.saturating_sub(self.decoded_frames);
        let frames_to_pull = if self.input_ended { 0 } else { missing_frames };
        let channels = usize::from(self.ring.channels);
        let start_sample = self.decoded_frames.saturating_mul(channels);
        let stored_samples = frames_to_pull.saturating_mul(channels);
        let decoded_pointer = self.ring.decoded_slots.as_ptr().cast::<f32>().cast_mut();
        // SAFETY: The claimed consumer exclusively owns decoded_slots, the
        // retained prefix and writable suffix do not overlap, and both counts
        // are capped by the ring's fixed allocation.
        let decoded = unsafe {
            std::slice::from_raw_parts_mut(decoded_pointer.add(start_sample), stored_samples)
        };
        let read = self.read_interleaved_inner(decoded, frames_to_pull, true, false, || {});
        if read.status == StreamingReadStatus::Flushed || read.generation_changed {
            self.decoded_frames = 0;
            self.input_ended = false;
            self.underrun_phase = 0.0;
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

    pub(crate) fn resample_input(&self) -> &[f32] {
        let samples = self
            .decoded_frames
            .saturating_mul(usize::from(self.ring.channels));
        let decoded_pointer = self.ring.decoded_slots.as_ptr().cast::<f32>();
        // SAFETY: The claimed consumer exclusively owns decoded_slots and the
        // retained prefix was initialized by pull_resample_input.
        unsafe { std::slice::from_raw_parts(decoded_pointer, samples) }
    }

    pub(crate) fn discard_resample_input(&mut self, frames: usize) {
        let frames = frames.min(self.decoded_frames);
        let channels = usize::from(self.ring.channels);
        let discarded_samples = frames.saturating_mul(channels);
        let remaining_frames = self.decoded_frames - frames;
        let remaining_samples = remaining_frames.saturating_mul(channels);
        let decoded_pointer = self.ring.decoded_slots.as_ptr().cast::<f32>().cast_mut();
        // SAFETY: Both regions are inside decoded_slots. ptr::copy permits the
        // overlap created when the retained suffix moves to the front.
        unsafe {
            std::ptr::copy(
                decoded_pointer.add(discarded_samples),
                decoded_pointer,
                remaining_samples,
            );
        }
        self.decoded_frames = remaining_frames;
        self.commit_consumed_frames(frames);
    }

    pub(crate) fn resample_input_drained(&self) -> bool {
        self.input_ended && self.decoded_frames == 0
    }

    pub(crate) fn record_resample_underrun(
        &mut self,
        missing_output_frames: usize,
        src_rate: u32,
        dst_rate: u32,
    ) {
        if !self.ring.primed.load(Ordering::Acquire)
            || self.input_ended
            || missing_output_frames == 0
            || src_rate == 0
            || dst_rate == 0
        {
            return;
        }
        let missing_source_frames =
            self.underrun_phase + missing_output_frames as f64 * src_rate as f64 / dst_rate as f64;
        let whole_frames = missing_source_frames.floor() as u64;
        self.underrun_phase = missing_source_frames - whole_frames as f64;
        self.ring
            .underrun_frames
            .fetch_add(whole_frames, Ordering::Relaxed);
    }

    #[cfg(test)]
    pub(crate) fn read_interleaved(
        &mut self,
        output: &mut [f32],
        requested_frames: usize,
    ) -> StreamingRead {
        self.read_interleaved_inner(output, requested_frames, false, true, || {})
    }

    #[cfg(test)]
    pub(crate) fn read_interleaved_with_test_hook(
        &mut self,
        output: &mut [f32],
        requested_frames: usize,
        after_first_frame: impl FnOnce(),
    ) -> StreamingRead {
        self.read_interleaved_inner(output, requested_frames, false, true, after_first_frame)
    }

    fn read_interleaved_inner(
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

        let published_write = self.ring.write_position.load(Ordering::Acquire);
        let available_frames = published_write
            .wrapping_sub(self.read_position)
            .min(self.ring.capacity_frames)
            .min(stored_frames);

        let mut after_first_frame = Some(after_first_frame);
        for frame in 0..available_frames {
            let ring_frame = self.read_position.wrapping_add(frame) % self.ring.capacity_frames;
            let ring_start = ring_frame * channels;
            let output_start = frame * channels;
            for channel in 0..channels {
                // SAFETY: The Acquire load published this frame and the active
                // control bit prevents a flush from reclaiming it during copy.
                output[output_start + channel] =
                    unsafe { *self.ring.slots[ring_start + channel].get() };
            }
            if let Some(after_first_frame) = after_first_frame.take() {
                after_first_frame();
            }
        }

        let new_read_position = self.read_position.wrapping_add(available_frames);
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
