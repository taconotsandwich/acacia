use acacia_ecs::Resource;
use std::sync::{
    Arc, Mutex, Weak,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

use super::beat_clock::{BeatClock, SharedMusicalSchedule, TempoMap};
use super::deadline::BeatClockSchedulingInternal;
use super::{AudioScheduledTime, Quantization};

pub struct DspClock {
    samples: AtomicU64,
    sample_rate: u32,
    paused: Arc<AtomicBool>,
    manual_output: Arc<AtomicBool>,
    #[cfg(feature = "test-support")]
    pub session: Arc<std::sync::OnceLock<Arc<dyn SessionRuntime>>>,
    #[cfg(not(feature = "test-support"))]
    session: Arc<std::sync::OnceLock<Arc<dyn SessionRuntime>>>,
    session_epoch: Arc<AtomicU64>,
    /// Frames between a render and the speaker, as the output stream sees it.
    output_latency: AtomicU64,
    /// Woken off-callback when pause, manual output or session state changes.
    waker: Arc<Mutex<Option<std::task::Waker>>>,
    /// Control-thread weak link to the active `BeatClock` sharing this clock.
    musical_schedule: Mutex<Option<Weak<Mutex<SharedMusicalSchedule>>>>,
}

impl std::fmt::Debug for DspClock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DspClock")
            .field("samples", &self.samples.load(Ordering::Acquire))
            .field("sample_rate", &self.sample_rate)
            .field("paused", &self.paused.load(Ordering::Acquire))
            .field("output_latency", &self.output_latency_frames())
            .finish()
    }
}

impl DspClock {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            samples: AtomicU64::new(0),
            sample_rate,
            paused: Arc::new(AtomicBool::new(false)),
            manual_output: Arc::new(AtomicBool::new(false)),
            session: Arc::default(),
            session_epoch: Arc::default(),
            output_latency: AtomicU64::new(0),
            waker: Arc::default(),
            musical_schedule: Mutex::new(None),
        }
    }

    pub(super) fn set_musical_schedule(&self, schedule: Weak<Mutex<SharedMusicalSchedule>>) {
        *self
            .musical_schedule
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(schedule);
    }

    pub fn current_samples(&self) -> u64 {
        self.samples.load(Ordering::Acquire)
    }
    pub fn set_replay_sample(&self, sample: u64) {
        self.samples.store(sample, Ordering::Release);
    }

    /// The clock's sample rate (Hz).
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn current_seconds(&self) -> f64 {
        self.current_samples() as f64 / self.sample_rate as f64
    }

    pub fn samples_from_seconds(&self, seconds: f64) -> u64 {
        (seconds * self.sample_rate as f64) as u64
    }

    /// Advance the clock by `frames` samples. No-op when paused.
    pub fn advance(&self, frames: u64) {
        if !self.is_paused() {
            self.samples.fetch_add(frames, Ordering::Release);
        }
    }

    pub fn set_paused(&self, paused: bool) {
        if self.paused.swap(paused, Ordering::AcqRel) != paused {
            self.wake();
        }
    }

    pub fn session_suspended(&self) -> bool {
        self.session.get().is_some_and(|session| session.suspended())
    }
    pub fn session_capture_epoch(&self) -> u64 {
        self.session_epoch.load(Ordering::Acquire)
    }
    pub fn is_paused(&self) -> bool {
        self.manually_paused()
            || (!self.manual_output() && self.session.get().is_some_and(|session| session.suspended()))
    }

    /// The estimated frames between a sample the mixer renders now and the
    /// device playing it: the prepared blocks queued ahead of the device
    /// callback, the callback's own buffer, and the backend's playback delay
    /// when available. All frames use the mixer rate. Zero without an output stream.
    pub fn output_latency_frames(&self) -> u64 {
        self.output_latency.load(Ordering::Relaxed)
    }

    pub fn output_latency_seconds(&self) -> f64 {
        self.output_latency_frames() as f64 / f64::from(self.sample_rate)
    }
}

impl Resource for DspClock {}

/// The world's handle on the running DSP clock.
pub struct AudioClock(Arc<DspClock>);

/// What the audio crates need of an [`AudioClock`].
pub trait AudioClockInternal: Sized {
    fn from_dsp(clock: Arc<DspClock>) -> Self;
    fn dsp(&self) -> &Arc<DspClock>;
}

impl AudioClockInternal for AudioClock {
    fn from_dsp(clock: Arc<DspClock>) -> Self {
        Self(clock)
    }

    fn dsp(&self) -> &Arc<DspClock> {
        &self.0
    }
}

impl Resource for AudioClock {}

#[cfg(test)]
#[path = "../tests/clock/dsp_clock/mod.rs"]
mod tests;

pub trait SessionRuntime: std::any::Any + Send + Sync + std::panic::UnwindSafe + std::panic::RefUnwindSafe {
    fn state(&self) -> crate::session::AudioSessionState;
    fn error(&self) -> Option<String>;
    fn resume(self: Arc<Self>) -> Result<(), acacia_audio_core::AudioError>;
    fn suspended(&self) -> bool;
    fn output_mode_changed(&self);
}
pub trait DspClockInternal: Sized {
    fn session_runtime(
        &self,
        create: impl FnOnce(Arc<AtomicU64>) -> Arc<dyn SessionRuntime>,
    ) -> Arc<dyn SessionRuntime>;

    fn advance_rendered(&self, frames: u64);

    fn manual_output(&self) -> bool;

    fn manually_paused(&self) -> bool;

    fn render_clock(&self) -> Self;

    fn set_manual_output(&self, manual: bool);

    fn set_output_latency_frames(&self, frames: u64);

    fn set_waker(&self, waker: Option<std::task::Waker>);

    fn wake(&self);

    fn schedule_quantized(
        &self,
        clock: Arc<DspClock>,
        sink: Arc<dyn crate::ports::DeadlineSink>,
        generation: u64,
        quantization: Quantization,
    ) -> Result<AudioScheduledTime, acacia_audio_core::AudioError>;
}

impl DspClockInternal for DspClock {
    fn session_runtime(
        &self,
        create: impl FnOnce(Arc<AtomicU64>) -> Arc<dyn SessionRuntime>,
    ) -> Arc<dyn SessionRuntime> {
        Arc::clone(self.session.get_or_init(|| create(Arc::clone(&self.session_epoch))))
    }

    fn advance_rendered(&self, frames: u64) {
        self.samples.fetch_add(frames, Ordering::Release);
    }

    fn manual_output(&self) -> bool {
        self.manual_output.load(Ordering::Acquire)
    }

    fn manually_paused(&self) -> bool {
        self.paused.load(Ordering::Acquire)
    }

    fn render_clock(&self) -> Self {
        Self {
            samples: AtomicU64::new(self.current_samples()),
            sample_rate: self.sample_rate,
            paused: Arc::clone(&self.paused),
            manual_output: Arc::clone(&self.manual_output),
            session: Arc::clone(&self.session),
            session_epoch: Arc::clone(&self.session_epoch),
            output_latency: AtomicU64::new(0),
            waker: Arc::clone(&self.waker),
            musical_schedule: Mutex::new(None),
        }
    }

    fn set_manual_output(&self, manual: bool) {
        if self.manual_output.swap(manual, Ordering::AcqRel) != manual {
            if let Some(session) = self.session.get() {
                session.output_mode_changed();
            } else {
                self.session_epoch.fetch_add(1, Ordering::Release);
            }
            self.wake();
        }
    }

    fn set_output_latency_frames(&self, frames: u64) {
        self.output_latency.store(frames, Ordering::Relaxed);
    }

    fn set_waker(&self, waker: Option<std::task::Waker>) {
        *self.waker.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = waker;
    }

    fn wake(&self) {
        let waker = self
            .waker
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    fn schedule_quantized(
        &self,
        clock: Arc<DspClock>,
        sink: Arc<dyn crate::ports::DeadlineSink>,
        generation: u64,
        quantization: Quantization,
    ) -> Result<AudioScheduledTime, acacia_audio_core::AudioError> {
        let linked = self
            .musical_schedule
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
            .and_then(Weak::upgrade);
        if let Some(shared) = linked {
            let mut schedule = shared.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            let snapshot = schedule.snapshot_clock(Arc::clone(&clock));
            let beat = snapshot.quantized_beat(quantization)?;
            let sample = snapshot.sample_for_beat(beat);
            return schedule.retain_beat(clock, sink, generation, beat, sample);
        }
        let fallback = BeatClock::unregistered(
            Arc::clone(&clock),
            TempoMap::default(),
            4,
            4,
            480,
            0,
            clock.sample_rate(),
            Vec::new(),
        );
        let beat = fallback.quantized_beat(quantization)?;
        Ok(AudioScheduledTime::DspSample(fallback.sample_for_beat(beat)))
    }
}

impl DspClock {
    /// Operating-system audio ownership, also available on standalone capture clocks.
    pub fn session_state(&self) -> crate::session::AudioSessionState {
        self.session
            .get()
            .map_or(crate::session::AudioSessionState::Active, |session| session.state())
    }
    /// Last session or device failure, cleared by a new activation or platform transition.
    pub fn session_error(&self) -> Option<String> {
        self.session.get().and_then(|session| session.error())
    }
    /// Request activation after the OS requires application consent. Does not
    /// clear manual clock pause; refuses while a temporary interruption is active.
    pub fn resume_session(&self) -> Result<(), acacia_audio_core::AudioError> {
        #[cfg(target_arch = "wasm32")]
        if self.session.get().is_none() {
            return Err(acacia_audio_core::AudioError::Device(
                "no browser output owns this audio session".into(),
            ));
        }
        self.session.get().map_or(Ok(()), |session| session.clone().resume())
    }
}
