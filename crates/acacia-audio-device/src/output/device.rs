use super::*;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_mixer::clock::dsp_clock::DspClockInternal;
use std::sync::atomic::AtomicU64;
use std::sync::{Mutex, PoisonError, TryLockError};

#[cfg(feature = "test-support")]
pub mod build;

#[cfg(not(feature = "test-support"))]
mod build;

#[cfg(feature = "test-support")]
pub mod callback;

#[cfg(not(feature = "test-support"))]
mod callback;

#[cfg(feature = "test-support")]
pub mod failure;

#[cfg(not(feature = "test-support"))]
mod failure;
use failure::DeviceFailure;

#[cfg(any(target_os = "macos", target_os = "ios"))]
#[cfg(feature = "test-support")]
pub mod phase;

#[cfg(any(target_os = "macos", target_os = "ios"))]
#[cfg(not(feature = "test-support"))]
mod phase;

#[cfg(feature = "test-support")]
pub mod spec;

#[cfg(not(feature = "test-support"))]
mod spec;

#[cfg(feature = "test-support")]
pub mod stream;

#[cfg(not(feature = "test-support"))]
mod stream;
pub(super) use build::build_stream;
pub(super) use spec::{DeviceSpec, OutputDevice};
use stream::PlatformStream;

static NEXT_PORT: AtomicU64 = AtomicU64::new(1);
static ACTIVE_OUTPUT: AtomicU64 = AtomicU64::new(0);

pub(super) fn has_error() -> bool {
    ACTIVE_OUTPUT.load(Ordering::Acquire) & 1 != 0
}
test_access! {

/// Serializes ownership between device callbacks during replacement. The
/// callback only tries the lock. Manual rendering holds it after callbacks
/// have been suspended; the producer takes it when resizing callback storage.
/// Activation takes it briefly on the device owner thread to retire the old
/// callback before the replacement may advance the playback clock.
pub(super) struct DeviceConsumer {
    consumer: Mutex<Playback>,
    active: AtomicU64,
    route_changed: AtomicU64,
    manual_suspended: AtomicBool,
    device_epoch: AtomicU64,
    session: Arc<crate::session::Session>,
    clock: Arc<DspClock>,
    pub(super) format: acacia_audio_mixer::pcm::AudioPcmFormat,
    pub(super) memory: acacia_audio_core::AudioMemory,
    mix_layout: Arc<acacia_audio_mixer::mixer::prepared_layout::PreparedLayout>,
    diagnostics: AudioDiagnostics,
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) watch: crate::session::Watch,
    _reservation: acacia_audio_core::memory::MemoryReservation,
}
}

struct Playback {
    consumer: prepared::PreparedConsumer,
    cursor: convert::OutputCursor,
}

impl DeviceConsumer {
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn has_error(&self) -> bool {
        !self.clock.manual_output()
            && (self.active.load(Ordering::Acquire) & 1 != 0
                || self.device_epoch.load(Ordering::Acquire) != self.session.device_epoch())
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn fail_active_device(&self) {
        self.report_error(self.active.load(Ordering::Acquire) >> 1);
    }
    test_access! {

        pub(super) fn new(
            consumer: prepared::PreparedConsumer,
            format: acacia_audio_mixer::pcm::AudioPcmFormat,
            diagnostics: AudioDiagnostics,
            session: Arc<crate::session::Session>,
            memory: &acacia_audio_core::AudioMemory,
        ) -> Result<Arc<Self>, acacia_audio_core::AudioError> {
            let bytes = acacia_audio_core::memory::arc_storage_bytes::<Self>();
            let reservation = memory.reserve(
                acacia_audio_core::AudioMemoryCategory::Streams,
                bytes as u64,
            )?;
            let cursor = convert::OutputCursor::new(format.channels, memory)?;
            let result = Arc::new(Self {
                #[cfg(not(target_arch = "wasm32"))]
                watch: session.watch(),
                clock: consumer.clock(),
                mix_layout: Arc::clone(&consumer.mix_layout),
                consumer: Mutex::new(Playback { consumer, cursor }),
                active: AtomicU64::new(0),
                route_changed: AtomicU64::new(0),
                manual_suspended: AtomicBool::new(false),
                device_epoch: AtomicU64::new(session.device_epoch()),
                session,
                format,
                memory: memory.clone(),
                diagnostics,
                _reservation: reservation,
            });
            // pthread-backed std mutexes allocate their platform state on first use.
            // Initialize it here rather than in the first output callback.
            drop(result.consumer.try_lock());
            Ok(result)
        }
    }

    fn current(&self, port: u64) -> bool {
        !self.clock.manual_output()
            && !self.manual_suspended.load(Ordering::Acquire)
            && self.active.load(Ordering::Acquire) == port << 1
            && self.device_epoch.load(Ordering::Acquire) == self.session.device_epoch()
    }

    fn activate(&self, port: u64, epoch: u64) {
        let consumer = self.consumer.lock().unwrap_or_else(PoisonError::into_inner);
        consumer.consumer.set_host_delay(Duration::ZERO);
        self.device_epoch.store(epoch, Ordering::Release);
        self.active.store(port << 1, Ordering::Release);
    }

    fn report_route_change(&self, port: u64) {
        if self.current(port) {
            // Port identities increase, so a retiring callback cannot overwrite
            // a replacement's pending notice if activation races this report.
            self.route_changed.fetch_max(port, Ordering::Release);
        }
    }

    pub(super) fn take_route_change(&self) -> bool {
        let port = self.route_changed.swap(0, Ordering::AcqRel);
        port != 0 && self.current(port)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn suspend(&self) -> u64 {
        let _consumer = self.consumer.lock().unwrap_or_else(PoisonError::into_inner);
        self.active.swap(0, Ordering::AcqRel)
    }

    pub(super) fn begin_suspend(&self) {
        self.manual_suspended.store(true, Ordering::Release);
        let previous = self.active.load(Ordering::Acquire);
        let _ = ACTIVE_OUTPUT.compare_exchange(previous, 0, Ordering::AcqRel, Ordering::Acquire);
    }

    pub(super) fn resume_manual_suspend(&self) {
        ACTIVE_OUTPUT.store(self.active.load(Ordering::Acquire), Ordering::Release);
        self.manual_suspended.store(false, Ordering::Release);
    }

    pub(super) fn finish_suspend(&self) -> Result<bool, String> {
        match self.consumer.try_lock() {
            Ok(_) => Ok(true),
            Err(TryLockError::WouldBlock) => Ok(false),
            Err(TryLockError::Poisoned(_)) => Err("audio output consumer failed".into()),
        }
    }

    pub(super) fn render_manual(
        &self,
        producer: &mut prepared::RenderProducer,
        output: &mut [f32],
    ) -> Result<(), String> {
        let mut playback = self
            .consumer
            .try_lock()
            .map_err(|_| "audio output consumer is busy or failed".to_owned())?;
        let Playback { consumer, cursor } = &mut *playback;
        let start = self.clock.current_samples();
        let result = producer.render_manual(consumer, output);
        let frames = self.clock.current_samples().saturating_sub(start) as usize;
        cursor.advance_manual(
            output,
            frames,
            usize::from(self.format.channels),
            consumer.generation(),
        );
        result.map_err(|error| error.to_string())
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn prepare_callback(
        &self,
        producer: &mut prepared::RenderProducer,
        frames: usize,
    ) -> Result<(), acacia_audio_core::AudioError> {
        let mut consumer = self.consumer.lock().unwrap_or_else(PoisonError::into_inner);
        producer.prepare_callback(&mut consumer.consumer, frames)
    }

    fn report_error(&self, port: u64) {
        let expected = port << 1;
        if self
            .active
            .compare_exchange(expected, expected | 1, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            #[cfg(not(target_arch = "wasm32"))]
            let _ = self.watch.sender().try_send(());
        }
        let _ = ACTIVE_OUTPUT.compare_exchange(
            expected,
            expected | 1,
            Ordering::AcqRel,
            Ordering::Acquire,
        );
    }
}
test_access! {

pub(super) struct DeviceStream {
    requested_frames: Option<u32>,
    stream: Option<PlatformStream>,
    port: u64,
    pub(super) epoch: u64,
    failure: Arc<DeviceFailure>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) source_frames: usize,
}
}

impl DeviceStream {
    pub(super) fn buffering(&self) -> acacia_audio_mixer::buffering::AudioStreamBuffering {
        self.stream
            .as_ref()
            .map_or_else(Default::default, |stream| {
                stream.buffering(self.requested_frames)
            })
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn route(&self) -> Option<acacia_audio_mixer::backend::DeviceRoute> {
        self.stream.as_ref().and_then(PlatformStream::route)
    }

    pub(super) fn pause(&self) {
        if let Some(stream) = &self.stream {
            let _ = stream.pause();
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) fn stream(&self) -> &super::web_stream::Stream {
        let PlatformStream::Native(stream) =
            self.stream.as_ref().expect("web streams are never retired");
        stream
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn retire(&mut self, consumer: &DeviceConsumer) {
        self.failure.failed.store(true, Ordering::Release);
        consumer.report_error(self.port);
        self.stream.take();
    }

    pub(super) fn has_failed(&self) -> bool {
        self.failure.failed.load(Ordering::Acquire)
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) fn fail(&self, consumer: &DeviceConsumer) {
        self.failure.failed.store(true, Ordering::Release);
        consumer.report_error(self.port);
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn set_suspended(&self, suspended: bool, consumer: &DeviceConsumer) {
        if self.failure.failed.load(Ordering::Acquire) {
            return;
        }
        let Some(stream) = &self.stream else { return };
        let result = if suspended {
            stream.pause()
        } else {
            stream.play()
        };
        if let Err(error) = result {
            eprintln!("audio stream lifecycle error: {error}");
            self.failure.failed.store(true, Ordering::Release);
            consumer.report_error(self.port);
        }
    }
    test_access! {

        pub(super) fn start(&self, consumer: &DeviceConsumer) -> Result<(), String> {
            let suspended = consumer.session.suspended();
            // A replacement browser context must start its clock before the
            // observer can confirm activation. Prepared PCM remains paused until then.
            #[cfg(target_arch = "wasm32")]
            let suspended = suspended && consumer.session.state() != acacia_audio_mixer::session::AudioSessionState::Resuming;
            if self.epoch != consumer.session.device_epoch() || suspended {
                return Err("audio session changed while opening output".into());
            }
            #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
            self.stream
                .as_ref()
                .ok_or("audio output has been retired")?
                .play()
                .map_err(|e| format!("failed to start audio stream: {e}"))?;
            if self.failure.failed.load(Ordering::Acquire) {
                return Err("audio stream failed during startup".into());
            }
            consumer.activate(self.port, self.epoch);
            if !consumer.manual_suspended.load(Ordering::Acquire) {
                ACTIVE_OUTPUT.store(self.port << 1, Ordering::Release);
            }
            if self.failure.failed.load(Ordering::Acquire) {
                consumer.report_error(self.port);
                return Err("audio stream failed during activation".into());
            }
            Ok(())
        }
    }
}

#[cfg(target_arch = "wasm32")]
impl AudioOutputStream {
    pub(super) fn reopen_web(&mut self, config: &AudioConfig) -> Result<AudioOutputFormat, String> {
        if self.renderer.as_ref().is_some_and(RenderWorker::has_failed) {
            return Err("browser audio renderer stopped; restart the audio runtime".into());
        }
        let spec = DeviceSpec::select(config, Some(self.consumer.format))?;
        let stream = build_stream(
            &spec.device,
            cpal::StreamConfig {
                channels: spec.format.channels,
                sample_rate: spec.format.sample_rate,
                buffer_size: requested_stream_buffer_size(
                    config.buffer_size,
                    *spec.selected.buffer_size(),
                ),
            },
            spec.selected.sample_format(),
            self.consumer.clone(),
        )
        .map_err(|error| format!("failed to reopen browser output: {error}"))?;
        stream.start(&self.consumer)?;
        if self.renderer.is_none() {
            self.renderer =
                Some(RenderWorker::start(self.access.clone()).map_err(|error| error.to_string())?);
        }
        self.web_autoplay_resumed.store(false, Ordering::Release);
        self._stream = Some(stream);
        let mut format = spec.format;
        format.device_id.clear();
        format.device_name = "Default audio output".into();
        Ok(format)
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl AudioOutputStream {
    pub(super) fn switch_device(
        &mut self,
        config: &AudioConfig,
    ) -> Result<AudioOutputFormat, String> {
        let spec = DeviceSpec::select(config, Some(self.consumer.format))?;
        self.replace_device(config, spec)
    }

    fn replace_device(
        &mut self,
        config: &AudioConfig,
        spec: DeviceSpec,
    ) -> Result<AudioOutputFormat, String> {
        let (stream, selected) = selection::build_selected(
            spec.selected,
            config.buffer_size,
            || spec.current_format(),
            |config, sample_format, _| {
                build_stream(&spec.device, config, sample_format, self.consumer.clone())
            },
        )
        .map_err(|error| format!("failed to build replacement audio output: {error}"))?;
        let buffering = stream.buffering();
        if self.access.clock.manual_output() {
            {
                let mut producer = self
                    .access
                    .producer
                    .lock()
                    .map_err(|_| "audio renderer failed".to_owned())?;
                self.consumer
                    .prepare_callback(&mut producer, stream.source_frames)
                    .map_err(|error| error.to_string())?;
            }
            stream.start(&self.consumer)?;
            if self.renderer.is_none() {
                self.renderer = Some(
                    RenderWorker::start(self.access.clone()).map_err(|error| error.to_string())?,
                );
            }
            self._stream = Some(stream);
            self.access.leave_manual();
            self.web_autoplay_resumed.store(true, Ordering::Release);
            return Ok(AudioOutputFormat {
                buffering,
                sample_rate: selected.sample_rate(),
                channels: selected.channels(),
                ..spec.format
            });
        }
        let previous = self.consumer.suspend();
        let prepared = self
            .renderer
            .as_ref()
            .ok_or_else(|| "audio render worker is unavailable".to_owned())?
            .prepare_callback(self.consumer.clone(), stream.source_frames)
            .and_then(|()| stream.start(&self.consumer));
        if let Err(error) = prepared {
            let _consumer = self
                .consumer
                .consumer
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let current = self
                ._stream
                .as_ref()
                .expect("realtime output owns a device");
            let previous = previous | u64::from(current.failure.failed.load(Ordering::Acquire));
            self.consumer
                .device_epoch
                .store(current.epoch, Ordering::Release);
            self.consumer.active.store(previous, Ordering::Release);
            ACTIVE_OUTPUT.store(previous, Ordering::Release);
            return Err(error);
        }
        self._stream = Some(stream);
        Ok(AudioOutputFormat {
            buffering,
            sample_rate: selected.sample_rate(),
            channels: selected.channels(),
            ..spec.format
        })
    }
}

#[cfg(test)]
#[path = "../tests/output/device.rs"]
pub(crate) mod tests;
