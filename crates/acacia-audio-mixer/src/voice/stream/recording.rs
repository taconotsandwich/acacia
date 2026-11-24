use super::*;
use crate::command_capture::stream::StreamTrace;
use acacia_audio_capture_api::{RecordedStreamEvent as Event, RecordedStreamReadStatus as Status};

impl StreamingVoiceConsumer {
    pub(crate) fn capture_reads(&mut self, trace: StreamTrace) {
        self.trace = Some(trace);
    }
    pub(crate) fn recording_id(&self) -> Option<u64> {
        self.trace.as_ref().map(|trace| trace.id)
    }
    pub(crate) fn clear_capture_reads(&mut self) {
        self.trace = None;
    }
    test_access! {

        /// Claims the source, recording the claimed cursor or, in replay,
        /// restoring the recorded one.
        pub(crate) fn claim(self) -> StreamingVoiceSource {
            let trace = self.trace.clone();
            let mut source = self.claim_unrecorded();
            let Some(trace) = trace else {
                return source;
            };
            if !trace.is_replay() {
                trace.record(Event::Claim {
                    generation: source.generation,
                    consumed: source.ring.consumed_frames.load(Ordering::Acquire),
                });
            } else if let Some(Event::Claim {
                generation,
                consumed,
            }) = trace.next()
            {
                source.recorded_cursor(*generation, *consumed);
            } else {
                trace.fail();
            }
            source
        }
    }
}

impl StreamingVoiceSource {
    pub(crate) fn capture_reads(&mut self, trace: StreamTrace) {
        self.trace = Some(trace);
    }

    pub(crate) fn replace_capture_reads(
        &mut self,
        trace: Option<StreamTrace>,
    ) -> Option<StreamTrace> {
        std::mem::replace(&mut self.trace, trace)
    }

    pub(crate) fn clear_capture_reads(&mut self) {
        self.trace = None;
    }

    pub(crate) fn recorded_initial_stream(
        &self,
    ) -> Option<acacia_audio_capture_api::RecordedStream> {
        if self.read_started || self.decoded_frames != 0 || self.input_ended {
            return None;
        }
        self.recorded_stream()
    }

    pub(crate) fn recorded_stream(&self) -> Option<acacia_audio_capture_api::RecordedStream> {
        Some(acacia_audio_capture_api::RecordedStream {
            id: self.trace.as_ref()?.id,
            sample_rate: self.ring.sample_rate,
            channels: self.ring.channels,
            capacity_frames: self.buffer.capacity_frames,
            decoded_capacity_frames: self.decoded.len() / usize::from(self.ring.channels),
            claimed_cursor: Some(StreamingVoiceCursor {
                generation: self.generation,
                consumed_frames: self.ring.consumed_frames.load(Ordering::Acquire),
            }),
        })
    }

    fn recorded_cursor(&mut self, generation: u64, consumed: u64) {
        self.generation = generation;
        self.ring.consumed_frames.store(consumed, Ordering::Release);
    }
    test_access! {

        pub(crate) fn is_primed(&self) -> bool {
            if let Some(trace) = self.trace.as_ref().filter(|trace| trace.is_replay()) {
                return match trace.next() {
                    Some(Event::Primed { value }) => *value,
                    _ => {
                        trace.fail();
                        false
                    }
                };
            }
            let value = self.is_primed_inner();
            if let Some(trace) = &self.trace {
                trace.record(Event::Primed { value });
            }
            value
        }
    }
    test_access! {


        pub(crate) fn synchronize_resample_generation(&mut self) -> Option<bool> {
            if let Some(trace) = self.trace.as_ref().filter(|trace| trace.is_replay()) {
                let Some(Event::Synchronize {
                    changed,
                    generation,
                    consumed,
                }) = trace.next()
                else {
                    trace.fail();
                    return None;
                };
                let changed = *changed;
                let (generation, consumed) = (*generation, *consumed);
                self.recorded_cursor(generation, consumed);
                if changed == Some(true) {
                    self.decoded_frames = 0;
                    self.input_ended = false;
                    self.underrun_phase = 0.0;
                }
                return changed;
            }
            let changed = self.synchronize_resample_generation_inner();
            if let Some(trace) = &self.trace {
                trace.record(Event::Synchronize {
                    changed,
                    generation: self.generation,
                    consumed: self.ring.consumed_frames.load(Ordering::Acquire),
                });
            }
            changed
        }
    }

    pub(crate) fn drift_source_rate(
        &mut self,
        source_rate: f64,
        frames: usize,
        output_rate: u32,
        dsp_sample: u64,
        maximum: f64,
    ) -> f64 {
        if let Some(trace) = self.trace.as_ref().filter(|trace| trace.is_replay()) {
            if let Some(Event::Rate {
                source_rate: source,
                frames: count,
                output_rate: rate,
                dsp_sample: at,
                maximum: limit,
                result,
            }) = trace.next()
                && source_rate.to_bits() == source.to_bits()
                && frames == *count
                && output_rate == *rate
                && dsp_sample == *at
                && maximum.to_bits() == limit.to_bits()
            {
                return *result;
            }
            trace.fail();
            return source_rate;
        }
        let result =
            self.drift_source_rate_inner(source_rate, frames, output_rate, dsp_sample, maximum);
        if let Some(trace) = &self.trace {
            trace.record(Event::Rate {
                source_rate,
                frames,
                output_rate,
                dsp_sample,
                maximum,
                result,
            });
        }
        result
    }
    test_access! {

        pub(crate) fn pull_resample_input(&mut self, requested: usize) -> StreamingRead {
            self.read_started = true;
            if let Some(trace) = self.trace.as_ref().filter(|trace| trace.is_replay()) {
                let Some(Event::Pull {
                    requested: expected,
                    received,
                    status,
                    changed,
                    generation,
                    consumed,
                    ended,
                    pcm_bits,
                }) = trace.next()
                else {
                    trace.fail();
                    return StreamingRead::flushed(true);
                };
                if *expected != requested
                    || pcm_bits.len() > self.decoded.len()
                    || !pcm_bits
                        .len()
                        .is_multiple_of(usize::from(self.ring.channels))
                {
                    trace.fail();
                    return StreamingRead::flushed(true);
                }
                for (destination, bits) in self.decoded.iter_mut().zip(pcm_bits) {
                    *destination = f32::from_bits(*bits);
                }
                self.decoded_frames = pcm_bits.len() / usize::from(self.ring.channels);
                self.input_ended = *ended;
                self.generation = *generation;
                self.ring
                    .consumed_frames
                    .store(*consumed, Ordering::Release);
                let status = match status {
                    Status::Running => StreamingReadStatus::Running,
                    Status::Flushed => StreamingReadStatus::Flushed,
                    Status::Ended => StreamingReadStatus::Ended,
                };
                if status == StreamingReadStatus::Flushed || *changed {
                    self.underrun_phase = 0.0;
                }
                return StreamingRead {
                    frames_read: *received,
                    status,
                    generation_changed: *changed,
                };
            }
            let result = self.pull_resample_input_inner(requested);
            if let Some(trace) = &self.trace {
                let status = match result.status {
                    StreamingReadStatus::Running => Status::Running,
                    StreamingReadStatus::Flushed => Status::Flushed,
                    StreamingReadStatus::Ended => Status::Ended,
                };
                trace.record(Event::Pull {
                    requested,
                    received: result.frames_read,
                    status,
                    changed: result.generation_changed,
                    generation: self.generation,
                    consumed: self.ring.consumed_frames.load(Ordering::Acquire),
                    ended: self.input_ended,
                    pcm_bits: self.resample_input(),
                });
            }
            result
        }
    }

    pub(crate) fn processing_cursor(&self) -> StreamingVoiceCursor {
        if let Some(trace) = self.trace.as_ref().filter(|trace| trace.is_replay()) {
            return match trace.next() {
                Some(Event::Cursor {
                    generation,
                    consumed,
                }) => StreamingVoiceCursor {
                    generation: *generation,
                    consumed_frames: *consumed,
                },
                _ => {
                    trace.fail();
                    StreamingVoiceCursor {
                        generation: self.generation,
                        consumed_frames: 0,
                    }
                }
            };
        }
        let cursor = self.processing_cursor_inner();
        if let Some(trace) = &self.trace {
            trace.record(Event::Cursor {
                generation: cursor.generation,
                consumed: cursor.consumed_frames,
            });
        }
        cursor
    }
}
