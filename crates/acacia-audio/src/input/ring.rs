//! The capture ring between the device callback and the game thread.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering, fence};
use std::sync::{Arc, Mutex, PoisonError};

use crate::clock::DspClock;
use crate::voice::stream::StreamingVoiceProducer;

#[cfg(test)]
use super::AudioTimestampSource;
use super::timestamp::{CaptureBlock, CaptureTimestamp};
use super::{AudioInputDiagnostics, AudioInputPosition, AudioPcmRead};
mod checkpoint;
pub(crate) use checkpoint::PcmWriterCheckpoint;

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
    capture_clock: Option<Arc<DspClock>>,
    #[cfg(target_os = "ios")]
    processing: Mutex<(super::AudioInputProcessingStatus, bool)>,
    subscriptions: Option<Mutex<crate::pcm::input::Control>>,
    stamp: ClockStamp,
    overflow_frames: AtomicU64,
    overflows: AtomicU64,
    lost: AtomicBool,
    discontinuous: AtomicBool,
    replay_source_frame: AtomicU64,
    replay_has_source_frame: AtomicBool,
    #[cfg(all(not(target_arch = "wasm32"), any(not(target_os = "android"), test)))]
    discontinuity_epoch: AtomicU64,
    error: Mutex<Option<String>>,
    device: Mutex<Option<super::DeviceFormat>>,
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
    pub(crate) fn suspended(&self) -> bool {
        self.capture_clock
            .as_ref()
            .is_some_and(|clock| clock.manual_output() || clock.session.suspended())
    }

    pub(super) fn capture_epoch(&self) -> u64 {
        self.capture_clock
            .as_ref()
            .map_or(0, |clock| clock.session.capture_epoch())
    }

    #[cfg(target_os = "ios")]
    pub(crate) fn set_processing(&self, status: super::AudioInputProcessingStatus, remote: bool) {
        *self
            .processing
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = (status, remote);
    }

    #[cfg(target_os = "ios")]
    pub(super) fn processing_status(&self) -> super::AudioInputProcessingStatus {
        let (mut status, remote) = *self
            .processing
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if remote {
            status.echo_cancellation = super::ios::processing::status().echo_cancellation;
        }
        status
    }

    #[cfg(all(not(target_arch = "wasm32"), any(not(target_os = "android"), test)))]
    pub(super) fn set_device_format(&self, format: super::DeviceFormat) {
        *self.device.lock().unwrap_or_else(PoisonError::into_inner) = Some(format);
    }

    #[cfg(all(not(target_arch = "wasm32"), any(not(target_os = "android"), test)))]
    pub(super) fn set_device_route(&self, route: crate::backend::DeviceRoute) {
        if let Some(device) = self
            .device
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_mut()
        {
            device.id = route.id;
            device.name = route.name;
            device.buffering = route.buffering;
        }
    }

    pub(super) fn apply_device_format(&self, format: &mut super::AudioInputFormat) {
        if let Some(device) = self
            .device
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
        {
            format.device_id.clone_from(&device.id);
            format.device_name.clone_from(&device.name);
            format.device_sample_rate = device.sample_rate;
            format.device_channels = device.channels;
            format.buffering = device.buffering;
        }
    }
    pub(crate) fn report_discontinuity(&self, overrun: bool) {
        if overrun {
            // The host reports an overrun without a lost-frame count.
            self.overflows.fetch_add(1, Ordering::Relaxed);
        }
        self.discontinuous.store(true, Ordering::Release);
    }

    #[cfg(all(not(target_arch = "wasm32"), any(not(target_os = "android"), test)))]
    pub(super) fn report_host_discontinuity(&self, overrun: bool) {
        self.report_discontinuity(overrun);
        self.discontinuity_epoch.fetch_add(1, Ordering::Release);
    }

    #[cfg(all(not(target_arch = "wasm32"), any(not(target_os = "android"), test)))]
    pub(crate) fn discontinuity_epoch(&self) -> u64 {
        self.discontinuity_epoch.load(Ordering::Acquire)
    }

    pub(crate) fn attach_pcm<T>(
        &self,
        create: impl FnOnce(
            crate::AudioPcmFormat,
            Arc<DspClock>,
        ) -> Result<(crate::pcm::Tap, T), crate::AudioError>,
    ) -> Result<T, crate::AudioError> {
        self.subscriptions
            .as_ref()
            .ok_or(crate::AudioError::InvalidParameter {
                name: "input",
                reason: "capture subscriptions are unavailable",
            })?
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .attach(create)
    }
    pub(crate) fn drain_subscriptions(&self) {
        if let Some(control) = &self.subscriptions {
            control
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .drain();
        }
    }
    pub(crate) fn finish_subscriptions(&self) {
        if let Some(control) = &self.subscriptions {
            control
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .finish();
        }
    }
    pub(crate) fn monitor_drift(&self) -> Option<super::AudioInputDriftStatus> {
        self.monitor
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()?
            .drift_status()
    }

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
    capture_epoch: u64,
    subscriptions: Option<crate::pcm::input::Writer>,
    producer: rtrb::Producer<f32>,
    blocks: rtrb::Producer<CaptureBlock>,
    device_frames: u64,
    #[cfg(any(test, all(not(target_arch = "wasm32"), not(target_os = "android"))))]
    sample_rate: u32,
    channels: usize,
    captured: u64,
    last_source_frame: Option<u64>,
    shared: Arc<CaptureShared>,
    clock: Arc<DspClock>,
}

impl CaptureWriter {
    #[cfg(all(not(target_arch = "wasm32"), any(not(target_os = "android"), test)))]
    pub(crate) fn format(&self) -> crate::AudioPcmFormat {
        crate::AudioPcmFormat {
            sample_rate: self.sample_rate,
            channels: self.channels as u16,
        }
    }
    /// Push the whole frames of `block`, hand them to the monitor voice when
    /// one is installed, and stamp the ring with the DSP clock. Frames that
    /// find no room are dropped and counted. Nothing here allocates or
    /// blocks: a monitor being installed or taken at this moment misses the
    /// block, which counts as monitor overflow.
    #[cfg(test)]
    pub(crate) fn write(&mut self, block: &[f32]) {
        self.write_at(
            block,
            CaptureTimestamp {
                host_time_nanos: (u128::from(self.device_frames) * 1_000_000_000
                    / u128::from(self.sample_rate)) as u64,
                callback_delay_nanos: 0,
                source: AudioTimestampSource::Estimated,
            },
        );
    }

    pub(super) fn write_at(&mut self, block: &[f32], time: CaptureTimestamp) {
        if self.shared.suspended() {
            self.shared.report_discontinuity(false);
            return;
        }
        let epoch = self.shared.capture_epoch();
        if self.capture_epoch != epoch {
            self.shared.report_discontinuity(false);
            self.capture_epoch = epoch;
        }
        let dsp_sample_rate = self.clock.sample_rate();
        let delay = (u128::from(time.callback_delay_nanos) * u128::from(dsp_sample_rate)
            / 1_000_000_000)
            .min(u128::from(u64::MAX)) as u64;
        self.write_stamped(
            block,
            AudioPcmRead {
                source_frame: self.device_frames,
                host_time_nanos: time.host_time_nanos,
                dsp_sample: self.clock.current_samples().saturating_sub(delay),
                dsp_sample_rate,
                timestamp_source: time.source,
                ..Default::default()
            },
        );
    }

    pub(crate) fn write_stamped(&mut self, block: &[f32], timestamp: AudioPcmRead) {
        self.write_stamped_observed(block, timestamp, |_, accepted| accepted);
    }

    pub(crate) fn write_stamped_observed(
        &mut self,
        block: &[f32],
        mut timestamp: AudioPcmRead,
        accept: impl FnOnce(usize, usize) -> usize,
    ) {
        let frames = block.len() / self.channels;
        if frames == 0 {
            return;
        }
        timestamp.discontinuous |= self.shared.discontinuous.swap(false, Ordering::AcqRel);
        let block = &block[..frames * self.channels];
        let room = if self.blocks.slots() == 0 {
            0
        } else {
            self.producer.slots() / self.channels
        };
        let pushed = accept(frames, frames.min(room)).min(frames).min(room);
        let (_, remainder) = self
            .producer
            .push_partial_slice(&block[..pushed * self.channels]);
        debug_assert!(remainder.is_empty());
        if pushed > 0 {
            self.last_source_frame = Some(timestamp.source_frame.saturating_add(pushed as u64));
            let packet = CaptureBlock {
                frames: pushed,
                timestamp,
            };
            self.blocks
                .push(packet)
                .expect("the sole producer reserved a metadata slot");
        }
        self.device_frames = self.device_frames.saturating_add(frames as u64);
        if let Some(subscriptions) = &mut self.subscriptions {
            subscriptions.write(block, timestamp);
        }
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
        self.captured = self.captured.saturating_add(pushed as u64);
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
    blocks: rtrb::Consumer<CaptureBlock>,
    pending: Option<CaptureBlock>,
    offset: usize,
    next_source_frame: Option<u64>,
    sample_rate: u32,
    channels: usize,
    consumed: u64,
    shared: Arc<CaptureShared>,
}

impl CaptureReader {
    pub(crate) fn available_frames(&self) -> usize {
        self.consumer.slots() / self.channels
    }

    pub(super) fn peek(&mut self) -> Option<AudioPcmRead> {
        if self.pending.is_none() {
            self.pending = self.blocks.pop().ok();
            self.offset = 0;
        }
        let packet = self.pending?;
        let mut timestamp = packet
            .timestamp
            .advance(self.offset as f64, self.sample_rate);
        let next_source_frame = self
            .next_source_frame
            .or_else(|| {
                self.shared
                    .replay_has_source_frame
                    .load(Ordering::Acquire)
                    .then(|| self.shared.replay_source_frame.load(Ordering::Relaxed))
            })
            .unwrap_or(timestamp.source_frame);
        timestamp.dropped_frames = timestamp.source_frame.saturating_sub(next_source_frame);
        timestamp.discontinuous = timestamp.source_frame != next_source_frame
            || (self.offset == 0 && packet.timestamp.discontinuous);
        Some(timestamp)
    }

    /// Read at most one stamped device block so gaps cannot be hidden
    /// inside a returned span.
    pub(crate) fn pop_frames(&mut self, out: &mut [f32]) -> AudioPcmRead {
        if out.len() < self.channels {
            return AudioPcmRead::default();
        }
        let Some(mut timestamp) = self.peek() else {
            return AudioPcmRead::default();
        };
        let packet = self.pending.expect("peek claimed a block");
        let frames = (out.len() / self.channels).min(packet.frames - self.offset);
        let samples = frames * self.channels;
        let (popped, _) = self.consumer.pop_partial_slice(&mut out[..samples]);
        debug_assert_eq!(popped.len(), samples);
        self.consumed = self.consumed.saturating_add(frames as u64);
        self.offset += frames;
        self.next_source_frame = Some(timestamp.source_frame.saturating_add(frames as u64));
        if self.offset == packet.frames {
            self.pending = None;
        }
        timestamp.frames = frames;
        timestamp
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
    sample_rate: u32,
    clock: Arc<DspClock>,
) -> (CaptureWriter, CaptureReader) {
    ring(
        capacity_frames,
        capacity_frames,
        channels,
        sample_rate,
        clock,
        true,
    )
}

pub(crate) fn pcm_ring(
    capacity_frames: usize,
    capacity_blocks: usize,
    channels: usize,
    sample_rate: u32,
    clock: Arc<DspClock>,
) -> (CaptureWriter, CaptureReader) {
    ring(
        capacity_frames,
        capacity_blocks,
        channels,
        sample_rate,
        clock,
        false,
    )
}

fn ring(
    capacity_frames: usize,
    capacity_blocks: usize,
    channels: usize,
    sample_rate: u32,
    clock: Arc<DspClock>,
    subscribable: bool,
) -> (CaptureWriter, CaptureReader) {
    let channels = channels.max(1);
    let (producer, consumer) = rtrb::RingBuffer::new(capacity_frames.max(1) * channels);
    let (block_tx, block_rx) = rtrb::RingBuffer::new(capacity_blocks.max(1));
    let (control, subscriptions) = if subscribable {
        let (control, writer) = crate::pcm::input::channel(
            crate::AudioPcmFormat {
                sample_rate,
                channels: channels as u16,
            },
            Arc::clone(&clock),
        );
        (Some(Mutex::new(control)), Some(writer))
    } else {
        (None, None)
    };
    let shared = Arc::new(CaptureShared {
        capture_clock: subscribable.then(|| Arc::clone(&clock)),
        subscriptions: control,
        ..Default::default()
    });
    let writer = CaptureWriter {
        capture_epoch: shared.capture_epoch(),
        subscriptions,
        producer,
        blocks: block_tx,
        device_frames: 0,
        #[cfg(any(test, all(not(target_arch = "wasm32"), not(target_os = "android"))))]
        sample_rate: sample_rate.max(1),
        channels,
        captured: 0,
        last_source_frame: None,
        shared: Arc::clone(&shared),
        clock,
    };
    let reader = CaptureReader {
        consumer,
        blocks: block_rx,
        pending: None,
        offset: 0,
        next_source_frame: None,
        sample_rate: sample_rate.max(1),
        channels,
        consumed: 0,
        shared,
    };
    (writer, reader)
}
