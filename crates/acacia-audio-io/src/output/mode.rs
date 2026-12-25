use super::*;
use acacia_audio_clock::clock::dsp_clock::DspClockInternal;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_mixer::AudioOutputMode;
use std::sync::{Mutex, MutexGuard, TryLockError};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PumpWait {
    Indefinite,
    Immediate,
    Backoff,
}

/// The output owner, producer worker and manual caller share one mixer.
/// The callback only accesses the consumer; it never acquires this mutex.
pub struct OutputAccess {
    pub(super) producer: Mutex<prepared::RenderProducer>,
    pub(super) consumer: Arc<device::DeviceConsumer>,
    pub(super) clock: Arc<DspClock>,
    wake: worker::RenderWake,
    manual_requested: AtomicBool,
    _reservation: acacia_audio_core::memory::MemoryReservation,
}

impl OutputAccess {
    pub fn take_route_change(&self) -> bool {
        self.consumer.take_route_change()
    }

    pub fn mode(&self) -> AudioOutputMode {
        if self.clock.manual_output() {
            acacia_audio_mixer::AudioOutputMode::Manual
        } else {
            acacia_audio_mixer::AudioOutputMode::Realtime
        }
    }
    pub(super) fn new(
        producer: prepared::RenderProducer,
        consumer: Arc<device::DeviceConsumer>,
        clock: Arc<DspClock>,
    ) -> Result<Arc<Self>, acacia_audio_core::AudioError> {
        let reservation = consumer.memory.reserve(
            acacia_audio_core::AudioMemoryCategory::Streams,
            acacia_audio_core::memory::arc_storage_bytes::<Self>() as u64,
        )?;
        consumer.begin_suspend();
        let wake = producer.wake.clone();
        let output = Arc::new(Self {
            producer: Mutex::new(producer),
            consumer,
            clock,
            wake,
            manual_requested: AtomicBool::new(true),
            _reservation: reservation,
        });
        drop(output.producer.try_lock());
        Ok(output)
    }

    pub(super) fn publish(self: &Arc<Self>, mode: AudioOutputMode) {
        let mut producer = self.producer.lock().expect("new output renderer");
        self.clock
            .set_manual_output(mode == acacia_audio_mixer::AudioOutputMode::Manual);
        producer.publish_output(self);
        if mode == acacia_audio_mixer::AudioOutputMode::Realtime {
            self.leave_manual();
        } else {
            self.clock.set_output_latency_frames(0);
        }
    }

    fn try_producer(&self) -> Result<Option<MutexGuard<'_, prepared::RenderProducer>>, OutputError> {
        match self.producer.try_lock() {
            Ok(producer) => Ok(Some(producer)),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Poisoned(_)) => Err(OutputError::RendererPoisoned),
        }
    }

    pub(super) fn pump(&self) -> PumpWait {
        if self.manual_requested.load(Ordering::Acquire) {
            return PumpWait::Indefinite;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.consumer.has_error() {
            return PumpWait::Indefinite;
        }
        let Ok(Some(mut producer)) = self.try_producer() else {
            return PumpWait::Backoff;
        };
        if self.manual_requested.load(Ordering::Acquire) {
            return PumpWait::Indefinite;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(frames) = producer.larger_callback()
            && let Err(error) = self.consumer.prepare_callback(&mut producer, frames)
        {
            eprintln!("audio output buffer preparation failed: {error}");
            self.consumer.fail_active_device();
            return PumpWait::Indefinite;
        }
        producer.pump()
    }

    /// Stop new production before waiting for any in-flight render or callback.
    /// A busy browser worker is retried on a later frame, never waited on here.
    pub(super) fn enter_manual(&self) -> Result<bool, OutputError> {
        self.manual_requested.store(true, Ordering::Release);
        self.consumer.begin_suspend();
        let Some(_producer) = self.try_producer()? else {
            return Ok(false);
        };
        if !self.consumer.finish_suspend()? {
            return Ok(false);
        }
        self.clock.set_manual_output(true);
        self.clock.set_output_latency_frames(0);
        Ok(true)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn notify_wake(&self) {
        self.wake.notify();
    }

    pub(super) fn leave_manual(&self) {
        self.clock.set_manual_output(false);
        self.consumer.resume_manual_suspend();
        self.manual_requested.store(false, Ordering::Release);
        self.wake.notify();
    }

    /// An unfinished handoff has not paused or dropped the physical stream.
    pub fn cancel_manual_request(&self) {
        if self.mode() == acacia_audio_mixer::AudioOutputMode::Realtime {
            self.leave_manual();
        }
    }

    pub fn drain_manual(&self) {
        if self.clock.manual_output()
            && let Ok(Some(mut producer)) = self.try_producer()
        {
            producer.drain_manual_commands();
        }
    }
    pub fn render_into(&self, output: &mut [f32]) -> Result<(), acacia_audio_core::AudioError> {
        let channels = usize::from(self.consumer.format.channels);
        if !output.len().is_multiple_of(channels) {
            return Err(acacia_audio_core::AudioError::InvalidParameter {
                name: "output",
                reason: "must contain whole interleaved mixer frames",
            });
        }
        let mut producer = self
            .try_producer()
            .map_err(|error| acacia_audio_core::AudioError::Device(error.to_string()))?
            .ok_or_else(|| acacia_audio_core::AudioError::Device("audio renderer is busy".into()))?;
        if !self.clock.manual_output() {
            return Err(acacia_audio_core::AudioError::Device(
                "audio output is not in manual mode".into(),
            ));
        }
        self.consumer
            .render_manual(&mut producer, output)
            .map_err(acacia_audio_core::AudioError::Device)
    }
}

pub struct OutputModeChange {
    pub format: Option<AudioOutputFormat>,
}

impl AudioOutputStream {
    pub(super) fn enter_manual(&mut self) -> Result<bool, OutputError> {
        if !self.access.enter_manual()? {
            return Ok(false);
        }
        if let Some(stream) = self._stream.take() {
            stream.pause();
        }
        self.web_autoplay_resumed.store(false, Ordering::Release);
        Ok(true)
    }
}
