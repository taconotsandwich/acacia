use super::*;
use crate::stream::restart::RestartSignal;

#[derive(Debug)]
pub(super) struct RestartReader {
    prefix: Arc<[f32]>,
    cursor: usize,
    signal: Arc<RestartSignal>,
    request: u64,
    synchronized: bool,
}

impl StreamingVoiceSource {
    pub(super) fn awaiting_restart(&self) -> bool {
        self.restart
            .as_ref()
            .is_some_and(|reader| reader.signal.generation(reader.request).is_none())
    }
    test_access! {
        pub(crate) fn set_restart_prefix(
            &mut self,
            prefix: Arc<[f32]>,
            signal: Arc<RestartSignal>,
            request: u64,
        ) {
            self.restart = Some(Box::new(RestartReader {
                prefix,
                cursor: 0,
                signal,
                request,
                synchronized: false,
            }));
        }
    }

    test_access! {
        pub(crate) fn restart(&mut self) {
            if self.trace.as_ref().is_some_and(|trace| trace.is_replay()) {
                // The captured reads include the cached opening and worker handoff.
                // Reset the same local state without starting an external decoder.
                self.decoded_frames = 0;
                self.input_ended = false;
                self.underrun_phase = 0.0;
                return;
            }
            let Some(reader) = &mut self.restart else {
                return;
            };
            reader.request = reader.signal.request();
            reader.cursor = 0;
            reader.synchronized = false;
            self.decoded_frames = 0;
            self.input_ended = false;
            self.underrun_phase = 0.0;
        }
    }

    pub(super) fn synchronize_restart(&mut self) {
        let Some(reader) = &mut self.restart else {
            return;
        };
        if reader.synchronized {
            return;
        }
        let Some(generation) = reader.signal.generation(reader.request) else {
            return;
        };
        let before = self.ring.control.load(Ordering::Acquire);
        if before & CONTROL_FLAGS != 0 || before & GENERATION_MASK != generation {
            return;
        }
        let position = self.ring.flush_position.load(Ordering::Acquire);
        if self.ring.control.load(Ordering::Acquire) != before {
            return;
        }
        self.generation = generation;
        self.read_position = position;
        // Cached prefix samples already in the decoded buffer and their resampler
        // history belong to this request and survive the worker's flush.
        reader.synchronized = true;
    }

    pub(super) fn pull_restart_input(&mut self, requested_frames: usize) -> StreamingRead {
        self.refill_manual(1);
        self.synchronize_restart();
        let channels = usize::from(self.ring.channels);
        let missing = requested_frames
            .min(self.decoded.len() / channels)
            .saturating_sub(self.decoded_frames);
        let start = self.decoded_frames * channels;
        // Taking the buffer splits its borrow from `self`; an empty boxed
        // slice neither allocates nor frees.
        let mut decoded = std::mem::take(&mut self.decoded);
        let suffix = &mut decoded[start..start + missing * channels];
        let reader = self.restart.as_mut().expect("restart source");
        let cached = (reader.prefix.len() / channels - reader.cursor).min(missing);
        suffix[..cached * channels].copy_from_slice(
            &reader.prefix[reader.cursor * channels..(reader.cursor + cached) * channels],
        );
        reader.cursor += cached;
        let ready = reader.synchronized && self.ring.primed.load(Ordering::Acquire);
        let read = if ready && cached < missing && !self.input_ended {
            self.read_interleaved_inner(
                &mut suffix[cached * channels..],
                missing - cached,
                true,
                false,
                || {},
            )
        } else {
            StreamingRead {
                frames_read: 0,
                status: StreamingReadStatus::Running,
                generation_changed: false,
            }
        };
        self.decoded = decoded;
        let received = if read.generation_changed || read.status == StreamingReadStatus::Flushed {
            0
        } else {
            read.frames_read
        };
        self.decoded_frames += cached + received;
        self.input_ended |= ready && read.status == StreamingReadStatus::Ended;
        StreamingRead {
            frames_read: cached + received,
            status: if self.input_ended {
                StreamingReadStatus::Ended
            } else {
                StreamingReadStatus::Running
            },
            generation_changed: false,
        }
    }
}
