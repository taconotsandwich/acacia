//! Microphone capture through a cpal input stream on its owner thread.

use std::str::FromStr;
use std::sync::Arc;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

use crate::AudioError;
use crate::clock::DspClock;
use crate::output::{
    ThreadOwner, requested_stream_buffer_size, select_f32_stream_config, should_retry_with_default,
};

use super::AudioTimestampSource;
use super::ring::{CaptureReader, CaptureWriter, capture_ring};
use super::timestamp::CaptureTimestamp;
use super::{AudioInputOptions, DeviceFormat, Opened};

/// The thread that keeps the stream.
pub(super) type Owner = ThreadOwner;

struct NativeInput {
    stream: cpal::Stream,
    session: Arc<crate::session::Session>,
    shared: Arc<super::ring::CaptureShared>,
    _watch: crate::session::Watch,
}

impl NativeInput {
    fn apply_session(&self) {
        let result = if self.session.suspended() {
            self.stream.pause()
        } else {
            self.stream.play()
        };
        if let Err(error) = result {
            self.shared
                .report_lost(format!("input stream lifecycle: {error}"));
        }
    }
}

/// Open the device on the thread that keeps the stream, preferring
/// `sample_rate` so no resampling is needed when the device supports it.
pub(super) fn open(
    options: &AudioInputOptions,
    clock: Arc<DspClock>,
    sample_rate: u32,
) -> Result<Opened, AudioError> {
    let options = options.clone();
    let (owner, (reader, device), _) = ThreadOwner::spawn_event_service(
        "acacia-audio-input",
        move || {
            let session = clock.session.clone();
            let watch = session.watch();
            session
                .ensure_platform()
                .map_err(|error| error.to_string())?;
            if session.suspended() {
                return Err("cannot open capture while the audio session is suspended".into());
            }
            let (stream, (reader, device)) =
                open_stream(&options, clock, sample_rate).map_err(|error| error.to_string())?;
            let events = watch.events.clone();
            let input = NativeInput {
                stream,
                session,
                shared: reader.shared().clone(),
                _watch: watch,
            };
            input.apply_session();
            Ok((input, (reader, device), events))
        },
        |_, (): ()| {},
        |input, ()| input.apply_session(),
    )
    .map_err(AudioError::Device)?;
    Ok(Opened {
        owner,
        reader,
        device,
    })
}

fn device_error(error: impl std::fmt::Display) -> AudioError {
    AudioError::Device(error.to_string())
}

fn find_device(host: &cpal::Host, requested: Option<&str>) -> Result<cpal::Device, AudioError> {
    match requested {
        Some(id) => {
            let parsed = cpal::DeviceId::from_str(id)
                .map_err(|error| AudioError::Device(format!("input device {id:?}: {error}")))?;
            host.device_by_id(&parsed)
                .ok_or_else(|| AudioError::Device(format!("input device {id:?} is not present")))
        }
        None => host
            .default_input_device()
            .ok_or_else(|| AudioError::Device("no default input device".to_string())),
    }
}

type StreamAndReader = (cpal::Stream, (CaptureReader, DeviceFormat));

fn open_stream(
    options: &AudioInputOptions,
    clock: Arc<DspClock>,
    sample_rate: u32,
) -> Result<StreamAndReader, AudioError> {
    #[cfg(target_os = "ios")]
    super::ios::prepare_session()?;
    let host = cpal::default_host();
    let device = find_device(&host, options.device.as_deref())?;
    let id = device.id().map(|id| id.to_string()).map_err(device_error)?;
    let name = device.description().map_or_else(
        |_| device.to_string(),
        |description| description.name().to_owned(),
    );
    let default_config = device.default_input_config().map_err(device_error)?;
    let supported: Vec<_> = device
        .supported_input_configs()
        .map_err(device_error)?
        .collect();
    let selected =
        select_f32_stream_config(sample_rate, default_config, &supported).ok_or_else(|| {
            AudioError::Device(format!("input device {name:?} has no f32 configuration"))
        })?;
    let supported_buffer = *selected.buffer_size();
    let mut stream_config = selected.config();
    stream_config.buffer_size = if options.buffer_size == 0 {
        cpal::BufferSize::Default
    } else {
        requested_stream_buffer_size(options.buffer_size, supported_buffer)
    };
    let format = DeviceFormat {
        id,
        name,
        channels: stream_config.channels,
        sample_rate: stream_config.sample_rate,
    };
    let capacity_frames =
        (u64::from(options.latency_ms) * u64::from(format.sample_rate) / 1000).max(1) as usize;
    let attempt = build_stream(&device, stream_config, capacity_frames, Arc::clone(&clock));
    let (stream, reader) = match attempt {
        Ok(opened) => opened,
        Err(error)
            if should_retry_with_default(&error)
                && matches!(stream_config.buffer_size, cpal::BufferSize::Fixed(_)) =>
        {
            stream_config.buffer_size = cpal::BufferSize::Default;
            build_stream(&device, stream_config, capacity_frames, clock).map_err(device_error)?
        }
        Err(error) => return Err(device_error(error)),
    };
    Ok((stream, (reader, format)))
}

fn build_stream(
    device: &cpal::Device,
    stream_config: cpal::StreamConfig,
    capacity_frames: usize,
    clock: Arc<DspClock>,
) -> Result<(cpal::Stream, CaptureReader), cpal::Error> {
    let channels = usize::from(stream_config.channels);
    let session = clock.session.clone();
    let mut capture_epoch = session.capture_epoch();
    let (mut writer, reader) =
        capture_ring(capacity_frames, channels, stream_config.sample_rate, clock);
    let shared = writer.shared();
    let stream = device.build_input_stream(
        stream_config,
        move |block: &[f32], info: &cpal::InputCallbackInfo| {
            let time = info.timestamp();
            write_capture_block(
                &mut writer,
                &session,
                &mut capture_epoch,
                block,
                CaptureTimestamp {
                    host_time_nanos: time.capture.as_nanos().min(u128::from(u64::MAX)) as u64,
                    callback_delay_nanos: time
                        .callback
                        .duration_since(time.capture)
                        .as_nanos()
                        .min(u128::from(u64::MAX)) as u64,
                    source: AudioTimestampSource::Host,
                },
            );
        },
        move |error| handle_stream_error(&shared, error),
        None,
    )?;
    stream.play()?;
    Ok((stream, reader))
}

fn write_capture_block(
    writer: &mut CaptureWriter,
    session: &crate::session::Session,
    capture_epoch: &mut u64,
    block: &[f32],
    timestamp: CaptureTimestamp,
) {
    if session.suspended() {
        return;
    }
    let epoch = session.capture_epoch();
    if epoch != *capture_epoch {
        writer.shared().report_discontinuity(false);
        *capture_epoch = epoch;
    }
    writer.write_at(block, timestamp);
}

fn handle_stream_error(shared: &super::ring::CaptureShared, error: cpal::Error) {
    if crate::output::requires_rebuild(error.kind()) {
        shared.report_lost(error.to_string());
    } else if matches!(
        error.kind(),
        cpal::ErrorKind::Xrun | cpal::ErrorKind::DeviceChanged
    ) {
        shared.report_discontinuity(error.kind() == cpal::ErrorKind::Xrun);
    }
}

#[cfg(test)]
#[path = "../tests/input/native_errors.rs"]
mod tests;
