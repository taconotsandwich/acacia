use super::*;
#[cfg(target_os = "ios")]
use crate::apple_io::Stream as PlatformStream;
#[cfg(not(target_os = "ios"))]
use cpal::Stream as PlatformStream;
use std::sync::atomic::{AtomicBool, Ordering};

pub(super) struct Stream {
    #[cfg(not(target_os = "ios"))]
    requested_frames: Option<u32>,
    stream: PlatformStream,
    capture: Arc<port::CapturePort>,
    id: u64,
}

impl Stream {
    pub(super) fn buffering(&self) -> acacia_audio_mixer::buffering::AudioStreamBuffering {
        #[cfg(not(target_os = "ios"))]
        return acacia_audio_mixer::buffering::stream_buffering(&self.stream, self.requested_frames);
        #[cfg(target_os = "ios")]
        Default::default()
    }

    pub(super) fn route(&self) -> Option<acacia_audio_mixer::backend::DeviceRoute> {
        #[cfg(not(target_os = "ios"))]
        return acacia_audio_mixer::backend::stream_route(&self.stream);
        #[cfg(target_os = "ios")]
        None
    }

    pub(super) fn apply_session(&self, suspended: bool) {
        let result = if suspended {
            self.stream.pause()
        } else {
            self.stream.play()
        };
        if let Err(error) = result {
            #[cfg(target_os = "ios")]
            let error = cpal::Error::with_message(cpal::ErrorKind::BackendError, error.to_string());
            self.capture.error(self.id, error);
        }
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.capture.retire(self.id);
    }
}

pub(super) fn open(
    device: &cpal::Device,
    config: &mut cpal::StreamConfig,
    sample_format: cpal::SampleFormat,
    capture: Arc<port::CapturePort>,
    processing: acacia_audio_mixer::input::processing::AudioInputProcessingOptions,
) -> Result<Stream, AudioError> {
    open_with_default_retry(config, |attempt| {
        build(device, attempt, sample_format, capture.clone(), processing)
    })
}

fn open_with_default_retry<T>(
    config: &mut cpal::StreamConfig,
    mut attempt: impl FnMut(cpal::StreamConfig) -> Result<T, OpenError>,
) -> Result<T, AudioError> {
    match attempt(*config) {
        Err(error) if error.retry_default() && matches!(config.buffer_size, cpal::BufferSize::Fixed(_)) => {
            config.buffer_size = cpal::BufferSize::Default;
            attempt(*config)
        }
        result => result,
    }
    .map_err(OpenError::into_audio)
}

fn build(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    sample_format: cpal::SampleFormat,
    capture: Arc<port::CapturePort>,
    processing: acacia_audio_mixer::input::processing::AudioInputProcessingOptions,
) -> Result<Stream, OpenError> {
    #[cfg(not(target_os = "ios"))]
    let _ = processing;
    let id = capture.next_id();
    let epoch = capture.session.device_epoch();
    let mut adapter = super::convert::CaptureAdapter::new(
        acacia_audio_pcm::AudioPcmFormat {
            sample_rate: config.sample_rate,
            channels: if cfg!(target_os = "ios") && capture.source_channel.is_some() {
                1
            } else {
                config.channels
            },
        },
        capture.format,
        if cfg!(target_os = "ios") {
            None
        } else {
            capture.source_channel
        },
        capture.shared.memory(),
    )?;
    let mut resume_epoch = capture.session.capture_epoch();
    let mut discontinuity_epoch = capture.shared.discontinuity_epoch();
    let writer = capture.clone();
    let errors = capture.clone();
    let failed = Arc::new(AtomicBool::new(false));
    let failed_callback = failed.clone();
    let mut receive = move |block: &[f32], time: CaptureTimestamp| {
        if !writer.accepts(id) {
            return;
        }
        let resumed = writer.session.capture_epoch();
        let discontinuity = writer.shared.discontinuity_epoch();
        if resumed != resume_epoch || discontinuity != discontinuity_epoch {
            adapter.reset();
            resume_epoch = resumed;
        }
        adapter.push(block, time, |samples, timestamp| writer.write(id, samples, timestamp));
        discontinuity_epoch = discontinuity;
    };
    let on_error = move |error: cpal::Error| {
        if crate::output::requires_rebuild(error.kind()) {
            failed_callback.store(true, Ordering::Release);
        }
        errors.error(id, error);
    };
    #[cfg(not(target_os = "ios"))]
    let stream = {
        let mut pcm = crate::device_pcm::DevicePcm::new(config.channels, sample_format, capture.shared.memory())?;
        device.build_input_stream_raw(
            config,
            sample_format,
            move |block: &cpal::Data, info: &cpal::InputCallbackInfo| {
                let time = info.timestamp();
                let timestamp = CaptureTimestamp {
                    host_time_nanos: time.capture.as_nanos().min(u128::from(u64::MAX)) as u64,
                    callback_delay_nanos: time
                        .callback
                        .duration_since(time.capture)
                        .as_nanos()
                        .min(u128::from(u64::MAX)) as u64,
                    source: AudioTimestampSource::Host,
                };
                pcm.input(block, |samples, offset| {
                    receive(samples, timestamp.advance(offset, config.sample_rate));
                });
            },
            on_error,
            acacia_audio_mixer::backend::stream_creation_timeout(device),
        )?
    };
    #[cfg(target_os = "ios")]
    let stream = {
        let _ = (device, sample_format);
        crate::apple_io::Stream::input(
            &capture.session,
            config,
            crate::apple_io::Processing {
                options: processing,
                source_channel: capture.source_channel,
                shared: capture.shared.clone(),
            },
            move |block, time| receive(block, time),
            on_error,
        )?
    };
    let stream = Stream {
        #[cfg(not(target_os = "ios"))]
        requested_frames: match config.buffer_size {
            cpal::BufferSize::Fixed(frames) => Some(frames),
            cpal::BufferSize::Default => None,
        },
        stream,
        capture,
        id,
    };
    stream.capture.activate(id, epoch);
    stream.stream.play()?;
    if failed.load(Ordering::Acquire)
        || epoch != stream.capture.session.device_epoch()
        || stream.capture.session.suspended()
    {
        return Err(cpal::Error::with_message(
            cpal::ErrorKind::StreamInvalidated,
            "input stream failed during activation",
        )
        .into());
    }
    Ok(stream)
}

enum OpenError {
    Backend(cpal::Error),
    Preparation(AudioError),
}

impl OpenError {
    fn retry_default(&self) -> bool {
        matches!(self, Self::Backend(error) if should_retry_with_default(error))
    }

    fn into_audio(self) -> AudioError {
        match self {
            Self::Backend(error) => device_error(error),
            Self::Preparation(error) => error,
        }
    }
}

impl From<cpal::Error> for OpenError {
    fn from(error: cpal::Error) -> Self {
        Self::Backend(error)
    }
}

impl From<AudioError> for OpenError {
    fn from(error: AudioError) -> Self {
        Self::Preparation(error)
    }
}

#[cfg(test)]
#[path = "../../tests/input/native_device.rs"]
mod tests;
