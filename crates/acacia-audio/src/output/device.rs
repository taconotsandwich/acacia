#[cfg(target_arch = "wasm32")]
use super::web_stream::Stream as PlatformStream;
use super::*;
#[cfg(target_os = "ios")]
use crate::apple_io::Stream as PlatformStream;
#[cfg(not(any(target_os = "ios", target_arch = "wasm32")))]
use cpal::Stream as PlatformStream;
use std::sync::atomic::AtomicU64;
use std::sync::{Mutex, PoisonError, TryLockError};

mod callback;

static NEXT_PORT: AtomicU64 = AtomicU64::new(1);
static ACTIVE_OUTPUT: AtomicU64 = AtomicU64::new(0);

pub(super) fn has_error() -> bool {
    ACTIVE_OUTPUT.load(Ordering::Acquire) & 1 != 0
}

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
    pub(super) format: crate::AudioPcmFormat,
    mix_layout: Arc<crate::SpeakerLayout>,
    diagnostics: AudioDiagnostics,
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) watch: crate::session::Watch,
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

    #[cfg(all(test, not(target_arch = "wasm32")))]
    pub(super) fn fail_active_device(&self) {
        self.report_error(self.active.load(Ordering::Acquire) >> 1);
    }

    pub(super) fn new(
        consumer: prepared::PreparedConsumer,
        format: crate::AudioPcmFormat,
        diagnostics: AudioDiagnostics,
        session: Arc<crate::session::Session>,
    ) -> Arc<Self> {
        Arc::new(Self {
            #[cfg(not(target_arch = "wasm32"))]
            watch: session.watch(),
            clock: consumer.clock(),
            mix_layout: Arc::clone(&consumer.mix_layout),
            consumer: Mutex::new(Playback {
                consumer,
                cursor: convert::OutputCursor::new(format.channels),
            }),
            active: AtomicU64::new(0),
            route_changed: AtomicU64::new(0),
            manual_suspended: AtomicBool::new(false),
            device_epoch: AtomicU64::new(session.device_epoch()),
            session,
            format,
            diagnostics,
        })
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
        producer.render_manual(consumer, output);
        let frames = self.clock.current_samples().saturating_sub(start) as usize;
        cursor.advance_manual(
            output,
            frames,
            usize::from(self.format.channels),
            consumer.generation(),
        );
        Ok(())
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn prepare_callback(&self, producer: &mut prepared::RenderProducer, frames: usize) {
        let mut consumer = self.consumer.lock().unwrap_or_else(PoisonError::into_inner);
        producer.prepare_callback(&mut consumer.consumer, frames);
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

pub(super) struct DeviceStream {
    #[cfg(not(any(target_os = "ios", target_arch = "wasm32")))]
    requested_frames: Option<u32>,
    stream: Option<PlatformStream>,
    port: u64,
    pub(super) epoch: u64,
    failed: Arc<AtomicBool>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) source_frames: usize,
}

impl DeviceStream {
    pub(super) fn buffering(&self) -> crate::AudioStreamBuffering {
        #[cfg(not(any(target_os = "ios", target_arch = "wasm32")))]
        return self
            .stream
            .as_ref()
            .map_or_else(Default::default, |stream| {
                crate::buffering::stream_buffering(stream, self.requested_frames)
            });
        #[cfg(any(target_os = "ios", target_arch = "wasm32"))]
        Default::default()
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn route(&self) -> Option<crate::backend::DeviceRoute> {
        #[cfg(not(target_os = "ios"))]
        return self.stream.as_ref().and_then(crate::backend::stream_route);
        #[cfg(target_os = "ios")]
        None
    }

    pub(super) fn pause(&self) {
        if let Some(stream) = &self.stream {
            let _ = stream.pause();
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) fn stream(&self) -> &PlatformStream {
        self.stream.as_ref().expect("web streams are never retired")
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn retire(&mut self, consumer: &DeviceConsumer) {
        self.failed.store(true, Ordering::Release);
        consumer.report_error(self.port);
        self.stream.take();
    }

    pub(super) fn has_failed(&self) -> bool {
        self.failed.load(Ordering::Acquire)
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) fn fail(&self, consumer: &DeviceConsumer) {
        self.failed.store(true, Ordering::Release);
        consumer.report_error(self.port);
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn set_suspended(&self, suspended: bool, consumer: &DeviceConsumer) {
        if self.failed.load(Ordering::Acquire) {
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
            self.failed.store(true, Ordering::Release);
            consumer.report_error(self.port);
        }
    }

    pub(super) fn start(&self, consumer: &DeviceConsumer) -> Result<(), String> {
        let suspended = consumer.session.suspended();
        // A replacement browser context must start its clock before the
        // observer can confirm activation. Prepared PCM remains paused until then.
        #[cfg(target_arch = "wasm32")]
        let suspended = suspended && consumer.session.state() != crate::AudioSessionState::Resuming;
        if self.epoch != consumer.session.device_epoch() || suspended {
            return Err("audio session changed while opening output".into());
        }
        #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
        self.stream
            .as_ref()
            .ok_or("audio output has been retired")?
            .play()
            .map_err(|e| format!("failed to start audio stream: {e}"))?;
        if self.failed.load(Ordering::Acquire) {
            return Err("audio stream failed during startup".into());
        }
        consumer.activate(self.port, self.epoch);
        ACTIVE_OUTPUT.store(self.port << 1, Ordering::Release);
        if self.failed.load(Ordering::Acquire) {
            consumer.report_error(self.port);
            return Err("audio stream failed during activation".into());
        }
        Ok(())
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

pub(super) fn build_stream(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    sample_format: cpal::SampleFormat,
    consumer: Arc<DeviceConsumer>,
) -> Result<DeviceStream, cpal::Error> {
    let epoch = consumer.session.device_epoch();
    let port = NEXT_PORT
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |value| {
            value.checked_add(1).filter(|next| *next <= u64::MAX >> 1)
        })
        .expect("audio output identity space exhausted");
    let failed = Arc::new(AtomicBool::new(false));
    let error_flag = failed.clone();
    let error_consumer = consumer.clone();
    let channels = usize::from(config.channels);
    let sample_rate = config.sample_rate;
    let mut adapter = convert::FormatAdapter::new(
        consumer.format,
        crate::AudioPcmFormat {
            channels: config.channels,
            sample_rate,
        },
        &consumer.mix_layout,
    )
    .map_err(|error| cpal::Error::with_message(cpal::ErrorKind::UnsupportedConfig, error))?;
    #[cfg(not(target_arch = "wasm32"))]
    let source_frames = adapter.source_frames(match config.buffer_size {
        cpal::BufferSize::Fixed(frames) => frames as usize,
        cpal::BufferSize::Default => FALLBACK_MAX_CALLBACK_FRAMES,
    });
    #[cfg(target_os = "ios")]
    let session = consumer.session.clone();
    let diagnostics = consumer.diagnostics.clone();
    let finish = move |frames: usize, missing: usize, stopwatch: Stopwatch| {
        let duration = Duration::from_secs_f64(frames as f64 / f64::from(sample_rate));
        if stopwatch.elapsed() > duration {
            diagnostics.record_callback_deadline_miss();
        }
        diagnostics.record_output_underrun(missing as u64);
    };
    #[cfg(any(target_os = "ios", target_arch = "wasm32"))]
    let render = move |data: &mut [f32]| {
        let stopwatch = Stopwatch::start();
        let missing = consumer.render(port, &mut adapter, data);
        finish(data.len() / channels, missing, stopwatch);
    };
    let on_error = move |error: cpal::Error| {
        if !requires_rebuild(error.kind()) {
            if error.kind() == cpal::ErrorKind::Xrun {
                error_consumer.diagnostics.record_host_xrun();
            } else if error.kind() == cpal::ErrorKind::DeviceChanged {
                error_consumer.report_route_change(port);
            }
            return;
        }
        eprintln!("audio stream error: {error}");
        error_flag.store(true, Ordering::Release);
        error_consumer.report_error(port);
    };
    #[cfg(not(any(target_os = "ios", target_arch = "wasm32")))]
    let stream = {
        let mut pcm = crate::device_pcm::DevicePcm::new(config.channels, sample_format)?;
        device.build_output_stream_raw(
            config,
            sample_format,
            move |data: &mut cpal::Data, info: &cpal::OutputCallbackInfo| {
                let stopwatch = Stopwatch::start();
                let frames = data.len() / channels;
                let missing =
                    consumer.render_pcm(port, &mut adapter, &mut pcm, data, info.timestamp());
                finish(frames, missing, stopwatch);
            },
            on_error,
            crate::backend::stream_creation_timeout(device),
        )?
    };
    #[cfg(target_os = "ios")]
    let stream = {
        let _ = (device, sample_format);
        crate::apple_io::Stream::output(&session, config, render, on_error)?
    };
    #[cfg(target_arch = "wasm32")]
    let stream = {
        let _ = (device, sample_format);
        PlatformStream::open(config, render, on_error)?
    };
    Ok(DeviceStream {
        #[cfg(not(any(target_os = "ios", target_arch = "wasm32")))]
        requested_frames: match config.buffer_size {
            cpal::BufferSize::Fixed(frames) => Some(frames),
            cpal::BufferSize::Default => None,
        },
        stream: Some(stream),
        port,
        epoch,
        failed,
        #[cfg(not(target_arch = "wasm32"))]
        source_frames,
    })
}

pub(super) struct DeviceSpec {
    pub(super) device: cpal::Device,
    pub(super) selected: cpal::SupportedStreamConfig,
    pub(super) format: AudioOutputFormat,
}

impl DeviceSpec {
    pub(super) fn current_format(&self) -> Result<cpal::SupportedStreamConfig, String> {
        let default = self
            .device
            .default_output_config()
            .map_err(|e| e.to_string())?;
        let supported = self
            .device
            .supported_output_configs()
            .map(|configs| configs.collect::<Vec<_>>())
            .unwrap_or_default();
        select_stream_config(default.sample_rate(), default, &supported)
            .ok_or_else(|| "device has no supported PCM configuration at its current rate".into())
    }

    pub(super) fn select(
        config: &AudioConfig,
        required: Option<crate::AudioPcmFormat>,
    ) -> Result<Self, String> {
        #[cfg(not(target_arch = "wasm32"))]
        let host =
            crate::backend::host_for(config.output_backend, config.output_device.as_deref())?;
        #[cfg(target_arch = "wasm32")]
        let host = {
            crate::backend::validate_web_output(
                config.output_backend,
                config.output_device.as_deref(),
            )
            .map_err(|error| error.to_string())?;
            cpal::default_host()
        };
        #[cfg(not(target_arch = "wasm32"))]
        let device = crate::devices::find_native_device(
            &host,
            crate::AudioDeviceKind::Output,
            config.output_device.as_deref(),
        )?;
        #[cfg(target_arch = "wasm32")]
        let device = host
            .default_output_device()
            .ok_or_else(|| "no default audio output device found".to_string())?;
        let default = device
            .default_output_config()
            .map_err(|e| format!("failed to get default output config: {e}"))?;
        let supported = device
            .supported_output_configs()
            .map(|configs| configs.collect::<Vec<_>>())
            .unwrap_or_default();
        let selected = required.and_then(|format| {
            crate::device_config::config_at_rate(format.sample_rate, format.channels, default, &supported)
                .filter(|candidate| candidate.channels() == format.channels)
        }).or_else(|| select_stream_config(config.sample_rate, default, &supported))
            .ok_or_else(|| format!("output device has no supported PCM configuration at {} Hz or its default rate {} Hz", config.sample_rate, default.sample_rate()))?;
        let format = AudioOutputFormat {
            buffering: Default::default(),
            backend: crate::AudioBackend::from_host(host.id())
                .map_err(|error| error.to_string())?,
            device_id: device.id().map(|id| id.to_string()).unwrap_or_default(),
            device_name: device.description().map_or_else(
                |_| device.to_string(),
                |description| description.name().to_owned(),
            ),
            sample_rate: selected.sample_rate(),
            channels: selected.channels(),
        };
        Ok(Self {
            device,
            selected,
            format,
        })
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
            stream.start(&self.consumer)?;
            {
                let mut producer = self
                    .access
                    .producer
                    .lock()
                    .map_err(|_| "audio renderer failed".to_owned())?;
                self.consumer
                    .prepare_callback(&mut producer, stream.source_frames);
            }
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
            let previous = previous | u64::from(current.failed.load(Ordering::Acquire));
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
mod tests;
