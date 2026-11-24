use super::*;
use crate::stream::worker::SharedDriver;
use acacia_audio_clock::DspClock;
use acacia_audio_clock::clock::dsp_clock::DspClockInternal;
use std::sync::Weak;
test_access! {

/// Only encoded clips can ask a decoder to make synchronous progress. Live
/// input and externally supplied PCM must never wait for another producer.
#[derive(Clone)]
pub(crate) struct DecoderRefill {
    driver: Weak<SharedDriver>,
    clock: Arc<DspClock>,
    // A Weak keeps the driver's allocation after its fields have been dropped.
    // Keep that allocation admitted until the final decoder reference goes away.
    _storage: Arc<acacia_audio_core::memory::MemoryReservation>,
}
}

impl DecoderRefill {
    fn active(&self) -> bool {
        self.clock.manual_output()
    }

    fn refill(&self, ready: impl Fn() -> bool) {
        if !self.active() {
            return;
        }
        let Some(driver) = self.driver.upgrade() else {
            return;
        };
        while !ready() {
            if driver.pump(true) == 0 {
                break;
            }
        }
    }
}

#[derive(Clone)]
pub struct PrimingSignal {
    primed: Arc<AtomicBool>,
    decoder: Option<DecoderRefill>,
}

impl fmt::Debug for PrimingSignal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PrimingSignal")
            .field("primed", &self.primed)
            .finish_non_exhaustive()
    }
}

impl PrimingSignal {
    test_access! {
        pub(crate) fn new(primed: Arc<AtomicBool>, decoder: Option<DecoderRefill>) -> Self {
            Self { primed, decoder }
        }
    }

    test_access! {

        pub(crate) fn ready(&self) -> bool {
            if let Some(decoder) = &self.decoder {
                decoder.refill(|| self.primed.load(Ordering::Acquire));
            }
            self.primed.load(Ordering::Acquire)
        }
    }
}

impl StreamingVoiceConsumer {
    pub(crate) fn set_decoder(
        &mut self,
        driver: Weak<SharedDriver>,
        clock: Arc<DspClock>,
        storage: Arc<acacia_audio_core::memory::MemoryReservation>,
    ) {
        self.decoder = Some(DecoderRefill {
            driver,
            clock,
            _storage: storage,
        });
    }

    pub(crate) fn decoded_capacity_frames(&self) -> usize {
        self.decoded.len() / usize::from(self.ring.channels)
    }
}

impl StreamingVoiceSource {
    pub(super) fn refill_manual(&self, frames: usize) {
        let Some(decoder) = &self.decoder else {
            return;
        };
        decoder.refill(|| {
            if self.awaiting_restart() {
                return false;
            }
            let control = self.ring.control.load(Ordering::Acquire);
            control & CONTROL_FLAGS == 0
                && self.ring.primed.load(Ordering::Acquire)
                && (self.ring.ended_generation.load(Ordering::Acquire) == control & GENERATION_MASK
                    || self.ring.buffered_frames()
                        >= frames.min(self.ring.capacity_frames.load(Ordering::Acquire)))
        });
    }

    pub(super) fn manual_decoder(&self) -> bool {
        self.decoder.as_ref().is_some_and(DecoderRefill::active)
    }

    pub(super) fn read_manual(
        &mut self,
        output: &mut [f32],
        requested: usize,
        stop_on_generation_change: bool,
        commit_on_read: bool,
        after_first_frame: impl FnOnce(),
    ) -> StreamingRead {
        output.fill(0.0);
        let channels = usize::from(self.ring.channels);
        let frames = requested.min(output.len() / channels);
        if frames == 0 {
            return self.read_interleaved_once(
                output,
                requested,
                stop_on_generation_change,
                commit_on_read,
                after_first_frame,
            );
        }
        let mut result = StreamingRead {
            frames_read: 0,
            status: StreamingReadStatus::Running,
            generation_changed: false,
        };
        let mut hook = Some(after_first_frame);
        // Each read releases the ring before the same decoder can refill it.
        // The decoded buffer covers a render block even with a one-ms ring.
        while result.frames_read < frames {
            let chunk = (frames - result.frames_read)
                .min(self.ring.capacity_frames.load(Ordering::Acquire));
            self.refill_manual(chunk);
            let start = result.frames_read * channels;
            let read = self.read_interleaved_once(
                &mut output[start..start + chunk * channels],
                chunk,
                stop_on_generation_change,
                commit_on_read,
                || {
                    if let Some(hook) = hook.take() {
                        hook();
                    }
                },
            );
            result.frames_read += read.frames_read;
            result.status = read.status;
            result.generation_changed |= read.generation_changed;
            if read.frames_read == 0
                || read.status != StreamingReadStatus::Running
                || read.generation_changed
            {
                break;
            }
        }
        result
    }
}
