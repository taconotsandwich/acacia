use super::*;
use std::sync::atomic::AtomicU64;
use std::sync::{Mutex, PoisonError, TryLockError};

static NEXT_PORT: AtomicU64 = AtomicU64::new(1);
static ACTIVE_OUTPUT: AtomicU64 = AtomicU64::new(0);

pub(super) fn has_error() -> bool {
    ACTIVE_OUTPUT.load(Ordering::Acquire) & 1 != 0
}

#[cfg(target_arch = "wasm32")]
pub(super) fn report_current_error() {
    ACTIVE_OUTPUT.fetch_or(1, Ordering::AcqRel);
}

/// Serializes ownership between device callbacks during replacement. The
/// callback only tries the lock; neither the renderer nor the game holds it.
/// Activation takes it briefly on the device owner thread to retire the old
/// callback before the replacement may advance the playback clock.
pub(super) struct DeviceConsumer {
    consumer: Mutex<prepared::PreparedConsumer>,
    active: AtomicU64,
    pub(super) format: crate::AudioPcmFormat,
    diagnostics: AudioDiagnostics,
}

impl DeviceConsumer {
    pub(super) fn new(
        consumer: prepared::PreparedConsumer,
        format: crate::AudioPcmFormat,
        diagnostics: AudioDiagnostics,
    ) -> Arc<Self> {
        Arc::new(Self {
            consumer: Mutex::new(consumer),
            active: AtomicU64::new(0),
            format,
            diagnostics,
        })
    }

    fn render(&self, port: u64, output: &mut [f32]) -> usize {
        output.fill(0.0);
        if self.active.load(Ordering::Acquire) >> 1 != port {
            return 0;
        }
        let mut consumer = match self.consumer.try_lock() {
            Ok(consumer) => consumer,
            Err(TryLockError::Poisoned(error)) => error.into_inner(),
            Err(TryLockError::WouldBlock) => {
                return output.len() / usize::from(self.format.channels);
            }
        };
        if self.active.load(Ordering::Acquire) >> 1 != port {
            return 0;
        }
        consumer.render(output)
    }

    fn activate(&self, port: u64) {
        let _consumer = self.consumer.lock().unwrap_or_else(PoisonError::into_inner);
        self.active.store(port << 1, Ordering::Release);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn suspend(&self) -> u64 {
        let _consumer = self.consumer.lock().unwrap_or_else(PoisonError::into_inner);
        self.active.swap(0, Ordering::AcqRel)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn prepare_callback(&self, producer: &mut prepared::RenderProducer, frames: usize) {
        let mut consumer = self.consumer.lock().unwrap_or_else(PoisonError::into_inner);
        producer.prepare_callback(&mut consumer, frames);
    }

    fn report_error(&self, port: u64) {
        let expected = port << 1;
        let _ = self.active.compare_exchange(
            expected,
            expected | 1,
            Ordering::AcqRel,
            Ordering::Acquire,
        );
        let _ = ACTIVE_OUTPUT.compare_exchange(
            expected,
            expected | 1,
            Ordering::AcqRel,
            Ordering::Acquire,
        );
    }
}

pub(super) struct DeviceStream {
    pub(super) stream: OutputStream,
    port: u64,
    failed: Arc<AtomicBool>,
}

impl DeviceStream {
    pub(super) fn start(&self, consumer: &DeviceConsumer) -> Result<(), String> {
        #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
        self.stream
            .play()
            .map_err(|e| format!("failed to start audio stream: {e}"))?;
        if self.failed.load(Ordering::Acquire) {
            return Err("audio stream failed during startup".into());
        }
        consumer.activate(self.port);
        ACTIVE_OUTPUT.store(self.port << 1, Ordering::Release);
        if self.failed.load(Ordering::Acquire) {
            consumer.report_error(self.port);
        }
        Ok(())
    }
}

pub(super) fn build_stream(
    renderer: &RenderWorker,
    device: &cpal::Device,
    config: cpal::StreamConfig,
    consumer: Arc<DeviceConsumer>,
) -> Result<DeviceStream, cpal::Error> {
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
    let stream = renderer.build_stream(
        device,
        config,
        move |data: &mut [f32], _info: &cpal::OutputCallbackInfo| {
            let stopwatch = Stopwatch::start();
            let frames = data.len() / channels;
            let missing = consumer.render(port, data);
            let duration = Duration::from_secs_f64(frames as f64 / f64::from(sample_rate));
            if stopwatch.elapsed() > duration {
                consumer.diagnostics.record_callback_deadline_miss();
            }
            consumer.diagnostics.record_output_underrun(missing as u64);
        },
        move |error| {
            eprintln!("audio stream error: {error}");
            error_flag.store(true, Ordering::Release);
            error_consumer.report_error(port);
        },
    )?;
    Ok(DeviceStream {
        stream,
        port,
        failed,
    })
}

pub(super) struct DeviceSpec {
    pub(super) device: cpal::Device,
    pub(super) selected: cpal::SupportedStreamConfig,
    pub(super) format: AudioOutputFormat,
}

impl DeviceSpec {
    pub(super) fn select(
        config: &AudioConfig,
        required: Option<crate::AudioPcmFormat>,
    ) -> Result<Self, String> {
        let host = cpal::default_host();
        #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
        let host = super::web_output_host(host);
        #[cfg(not(target_arch = "wasm32"))]
        let device = find_output_device(&host, config.output_device.as_deref())?;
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
        let selected = match required {
            Some(format) => supported.iter().filter(|candidate| candidate.channels() == format.channels && candidate.sample_format() == cpal::SampleFormat::F32).find_map(|candidate| candidate.try_with_sample_rate(format.sample_rate))
                .or_else(|| (default.channels() == format.channels && default.sample_rate() == format.sample_rate && default.sample_format() == cpal::SampleFormat::F32).then_some(default)),
            None => select_f32_stream_config(config.sample_rate, default, &supported),
        }.ok_or_else(|| match required {
            Some(format) => format!("output device has no f32 configuration matching the running mixer at {} Hz and {} channels", format.sample_rate, format.channels),
            None => format!("default audio output device has no f32 configuration at the requested {} Hz or default {} Hz rate (default sample format is {:?})", config.sample_rate, default.sample_rate(), default.sample_format()),
        })?;
        let format = AudioOutputFormat {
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
        let requested = cpal::StreamConfig {
            channels: spec.format.channels,
            sample_rate: spec.format.sample_rate,
            buffer_size: requested_stream_buffer_size(
                config.buffer_size,
                *spec.selected.buffer_size(),
            ),
        };
        let mut callback_frames =
            warm_callback_frames(requested.buffer_size, *spec.selected.buffer_size());
        let stream = match build_stream(
            &self.renderer,
            &spec.device,
            requested,
            self.consumer.clone(),
        ) {
            Err(error) if should_retry_with_default(&error) => {
                callback_frames =
                    warm_callback_frames(cpal::BufferSize::Default, *spec.selected.buffer_size());
                build_stream(
                    &self.renderer,
                    &spec.device,
                    cpal::StreamConfig {
                        buffer_size: cpal::BufferSize::Default,
                        ..requested
                    },
                    self.consumer.clone(),
                )
            }
            result => result,
        }
        .map_err(|error| format!("failed to build replacement audio output: {error}"))?;
        let previous = self.consumer.suspend();
        let prepared = self
            .renderer
            .prepare_callback(self.consumer.clone(), callback_frames)
            .and_then(|()| stream.start(&self.consumer));
        if let Err(error) = prepared {
            let _consumer = self
                .consumer
                .consumer
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            self.consumer.active.store(
                previous | u64::from(self._stream.failed.load(Ordering::Acquire)),
                Ordering::Release,
            );
            return Err(error);
        }
        self._stream = stream;
        Ok(spec.format)
    }
}

#[cfg(test)]
#[path = "../tests/output/device.rs"]
mod tests;
