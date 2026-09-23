//! The capture ring between the device callback and the game thread.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering, fence};
use std::sync::{Arc, Mutex, PoisonError};

use crate::clock::DspClock;
use crate::voice::stream::StreamingVoiceProducer;

use super::{AudioInputDiagnostics, AudioInputPosition};

/// The pair (frames captured, DSP sample at that moment) written by the
/// device callback and read by the game. A sequence lock keeps the two
/// values of one write together without blocking the callback.
#[derive(Default)]
pub(crate) struct ClockStamp {
    sequence: AtomicU64,
    captured: AtomicU64,
    dsp_sample: AtomicU64,
}

impl ClockStamp {
    pub(crate) fn store(&self, captured: u64, dsp_sample: u64) {
        let sequence = self.sequence.load(Ordering::Relaxed);
        self.sequence
            .store(sequence.wrapping_add(1), Ordering::Relaxed);
        fence(Ordering::Release);
        self.captured.store(captured, Ordering::Relaxed);
        self.dsp_sample.store(dsp_sample, Ordering::Relaxed);
        self.sequence
            .store(sequence.wrapping_add(2), Ordering::Release);
    }

    pub(crate) fn load(&self) -> (u64, u64) {
        loop {
            let before = self.sequence.load(Ordering::Acquire);
            if before & 1 == 1 {
                std::hint::spin_loop();
                continue;
            }
            let captured = self.captured.load(Ordering::Relaxed);
            let dsp_sample = self.dsp_sample.load(Ordering::Relaxed);
            fence(Ordering::Acquire);
            if self.sequence.load(Ordering::Relaxed) == before {
                return (captured, dsp_sample);
            }
        }
    }
}

/// What both ends of the ring see.
#[derive(Default)]
pub(crate) struct CaptureShared {
    stamp: ClockStamp,
    overflow_frames: AtomicU64,
    overflows: AtomicU64,
    lost: AtomicBool,
    error: Mutex<Option<String>>,
    /// The voice that plays the microphone while one is monitoring. The
    /// game locks it to install and take a producer; the callback only tries
    /// the lock, and only while `monitoring` is raised, so the game has
    /// always initialized the lock before the callback touches it.
    monitor: Mutex<Option<StreamingVoiceProducer>>,
    monitoring: AtomicBool,
    monitor_overflow_frames: AtomicU64,
    /// Underruns of monitors already taken back, so the count survives them.
    retired_monitor_underrun_frames: AtomicU64,
}

impl CaptureShared {
    /// Route every block from now on into `producer` as well. Returns the
    /// producer this one replaces.
    pub(crate) fn install_monitor(
        &self,
        producer: StreamingVoiceProducer,
    ) -> Option<StreamingVoiceProducer> {
        let mut monitor = self.monitor.lock().unwrap_or_else(PoisonError::into_inner);
        let replaced = monitor.replace(producer);
        self.monitoring.store(true, Ordering::Release);
        replaced
    }

    /// Take the monitor producer back from the callback.
    pub(crate) fn take_monitor(&self) -> Option<StreamingVoiceProducer> {
        let mut monitor = self.monitor.lock().unwrap_or_else(PoisonError::into_inner);
        self.monitoring.store(false, Ordering::Release);
        let producer = monitor.take()?;
        self.retired_monitor_underrun_frames
            .fetch_add(producer.underrun_frames(), Ordering::Relaxed);
        Some(producer)
    }

    fn monitor_underrun_frames(&self) -> u64 {
        let live = self
            .monitor
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map_or(0, StreamingVoiceProducer::underrun_frames);
        self.retired_monitor_underrun_frames
            .load(Ordering::Relaxed)
            .saturating_add(live)
    }

    /// Record the host's error. The game closes the capture when it looks.
    pub(crate) fn report_lost(&self, message: String) {
        let mut error = self.error.lock().unwrap_or_else(PoisonError::into_inner);
        error.get_or_insert(message);
        drop(error);
        self.lost.store(true, Ordering::Release);
    }

    pub(crate) fn lost(&self) -> bool {
        self.lost.load(Ordering::Acquire)
    }

    pub(crate) fn error(&self) -> Option<String> {
        self.error
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

/// The device callback's end of the ring.
pub(crate) struct CaptureWriter {
    producer: rtrb::Producer<f32>,
    channels: usize,
    captured: u64,
    shared: Arc<CaptureShared>,
    clock: Arc<DspClock>,
}

impl CaptureWriter {
    /// Push the whole frames of `block`, hand them to the monitor voice when
    /// one is installed, and stamp the ring with the DSP clock. Frames that
    /// find no room are dropped and counted. Nothing here allocates or
    /// blocks: a monitor being installed or taken at this moment misses the
    /// block, which counts as monitor overflow.
    pub(crate) fn write(&mut self, block: &[f32]) {
        let frames = block.len() / self.channels;
        let block = &block[..frames * self.channels];
        let room = self.producer.slots() / self.channels;
        let pushed = frames.min(room);
        let (_, remainder) = self
            .producer
            .push_partial_slice(&block[..pushed * self.channels]);
        debug_assert!(remainder.is_empty());
        if pushed < frames {
            let dropped = (frames - pushed) as u64;
            self.shared
                .overflow_frames
                .fetch_add(dropped, Ordering::Relaxed);
            self.shared.overflows.fetch_add(1, Ordering::Relaxed);
        }
        if self.shared.monitoring.load(Ordering::Acquire) {
            let queued = match self.shared.monitor.try_lock() {
                Ok(mut monitor) => monitor
                    .as_mut()
                    .map_or(0, |producer| producer.write_interleaved(block)),
                Err(_) => 0,
            };
            if queued < frames {
                self.shared
                    .monitor_overflow_frames
                    .fetch_add((frames - queued) as u64, Ordering::Relaxed);
            }
        }
        self.captured += pushed as u64;
        self.shared
            .stamp
            .store(self.captured, self.clock.current_samples());
    }

    pub(crate) fn shared(&self) -> Arc<CaptureShared> {
        Arc::clone(&self.shared)
    }
}

/// The game's end of the ring.
pub(crate) struct CaptureReader {
    consumer: rtrb::Consumer<f32>,
    channels: usize,
    consumed: u64,
    shared: Arc<CaptureShared>,
}

impl CaptureReader {
    pub(crate) fn available_frames(&self) -> usize {
        self.consumer.slots() / self.channels
    }

    /// Pop up to `out.len() / channels` whole frames into `out` and return
    /// how many came out.
    pub(crate) fn pop_frames(&mut self, out: &mut [f32]) -> usize {
        let frames = (out.len() / self.channels).min(self.available_frames());
        let samples = frames * self.channels;
        let (popped, _) = self.consumer.pop_partial_slice(&mut out[..samples]);
        debug_assert_eq!(popped.len(), samples);
        self.consumed += frames as u64;
        frames
    }

    pub(crate) fn position(&self) -> AudioInputPosition {
        let (captured, dsp_sample) = self.shared.stamp.load();
        AudioInputPosition {
            captured,
            consumed: self.consumed,
            dsp_sample,
        }
    }

    pub(crate) fn diagnostics(&self) -> AudioInputDiagnostics {
        AudioInputDiagnostics {
            overflow_frames: self.shared.overflow_frames.load(Ordering::Relaxed),
            overflows: self.shared.overflows.load(Ordering::Relaxed),
            monitor_overflow_frames: self.shared.monitor_overflow_frames.load(Ordering::Relaxed),
            monitor_underrun_frames: self.shared.monitor_underrun_frames(),
        }
    }

    pub(crate) fn shared(&self) -> &Arc<CaptureShared> {
        &self.shared
    }
}

/// A ring holding `capacity_frames` frames of `channels` interleaved
/// samples, stamped with `clock`.
pub(crate) fn capture_ring(
    capacity_frames: usize,
    channels: usize,
    clock: Arc<DspClock>,
) -> (CaptureWriter, CaptureReader) {
    let channels = channels.max(1);
    let (producer, consumer) = rtrb::RingBuffer::new(capacity_frames.max(1) * channels);
    let shared = Arc::new(CaptureShared::default());
    let writer = CaptureWriter {
        producer,
        channels,
        captured: 0,
        shared: Arc::clone(&shared),
        clock,
    };
    let reader = CaptureReader {
        consumer,
        channels,
        consumed: 0,
        shared,
    };
    (writer, reader)
}
