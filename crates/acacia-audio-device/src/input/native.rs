//! Microphone capture through a platform input stream on its owner thread.

use acacia_audio_mixer::input::AudioInputOptionsInternal;
use std::sync::Arc;

use cpal::traits::DeviceTrait;
#[cfg(not(target_os = "ios"))]
use cpal::traits::StreamTrait;

use crate::device_config::select_stream_config;
pub(crate) use crate::output::{
    ThreadOwner, requested_stream_buffer_size, should_retry_with_default,
};
use acacia_audio_core::AudioError;
use acacia_audio_mixer::clock::DspClock;

use super::{DeviceFormat, Opened};
use acacia_audio_mixer::input::ring::{CaptureReader, CaptureWriter, capture_ring};
#[cfg(any(not(target_os = "ios"), any(test, feature = "test-support")))]
use acacia_audio_mixer::input::timestamp::AudioTimestampSource;
use acacia_audio_mixer::input::timestamp::CaptureTimestamp;
use acacia_audio_mixer::input::types::AudioInputOptions;

#[cfg(feature = "test-support")]
pub mod convert;

#[cfg(not(feature = "test-support"))]
pub(crate) mod convert;

#[cfg(feature = "test-support")]
pub mod device;

#[cfg(not(feature = "test-support"))]
mod device;

#[cfg(feature = "test-support")]
pub mod port;

#[cfg(not(feature = "test-support"))]
mod port;

#[cfg(feature = "test-support")]
pub mod recovery;

#[cfg(not(feature = "test-support"))]
mod recovery;

#[cfg(any(target_os = "ios", any(test, feature = "test-support")))]
#[cfg(feature = "test-support")]
pub mod shared;

#[cfg(any(target_os = "ios", any(test, feature = "test-support")))]
#[cfg(not(feature = "test-support"))]
pub(crate) mod shared;

/// The thread that keeps the stream.
pub(super) type Owner = ThreadOwner;

struct NativeInput {
    stream: Option<device::Stream>,
    session: Arc<crate::session::Session>,
    capture: Arc<port::CapturePort>,
    options: AudioInputOptions,
    preferred_rate: u32,
    device_epoch: u64,
    resume_epoch: u64,
    last_rebuild: Option<std::time::Instant>,
    consecutive_rebuilds: u8,
    retry: recovery::Retry,
    #[cfg(target_os = "ios")]
    _processing: super::ios::processing::Lease,
    _watch: crate::session::Watch,
}

impl NativeInput {
    fn service(&mut self) -> Option<std::time::Instant> {
        if self.capture.shared.lost() {
            return None;
        }
        let epoch = self.session.device_epoch();
        if epoch != self.device_epoch {
            self.stream.take();
            self.device_epoch = epoch;
            self.last_rebuild = None;
            self.consecutive_rebuilds = 0;
            self.retry = recovery::Retry::default();
        }
        if self.capture.shared.suspended() {
            if let Some(stream) = &self.stream {
                stream.apply_session(true);
            }
            return None;
        }
        let resume_epoch = self.session.capture_epoch();
        let resumed = self.resume_epoch != resume_epoch;
        self.resume_epoch = resume_epoch;
        if self.capture.terminal() && !resumed {
            let error = self
                .capture
                .take_error()
                .unwrap_or_else(|| "input device stopped".into());
            #[cfg(target_os = "ios")]
            {
                self.session.device_unavailable(error);
                self.stream.take();
            }
            #[cfg(not(target_os = "ios"))]
            {
                // Release native ownership before another caller observes loss
                // and enumerates devices or opens a replacement input.
                self.stream.take();
                self.capture.shared.report_lost(error);
            }
            return None;
        }
        let now = std::time::Instant::now();
        if let Some(next) = self.retry.waiting(now) {
            return Some(next);
        }
        if self.stream.is_none() || self.capture.invalidated() || self.capture.terminal() {
            if self.rebuild().is_err() {
                if self.session.suspended() || self.device_epoch != self.session.device_epoch() {
                    return None;
                }
                return Some(self.retry.failed(now));
            }
            self.retry = recovery::Retry::default();
        }
        if let Some(stream) = &self.stream {
            stream.apply_session(false);
            if self.capture.take_route_change()
                && let Some(route) = stream.route()
            {
                self.capture.shared.set_device_route(route);
            }
        }
        None
    }

    fn rebuild(&mut self) -> Result<(), AudioError> {
        let now = std::time::Instant::now();
        let consecutive_rebuilds = if self
            .last_rebuild
            .is_some_and(|last| now.duration_since(last).as_secs() < 1)
        {
            self.consecutive_rebuilds.saturating_add(1)
        } else {
            1
        };
        if consecutive_rebuilds > 3 {
            return Err(AudioError::Device(
                "input repeatedly invalidated during recovery".into(),
            ));
        }
        // Drop the old device before opening its replacement, while retaining
        // the writer, subscribers, monitor, counters and native PCM format.
        self.stream.take();
        let (device, mut format, mut config, sample_format) =
            select_device(&self.options, self.preferred_rate)?;
        self.capture.shared.report_discontinuity(false);
        self.stream = Some(device::open(
            &device,
            &mut config,
            sample_format,
            self.capture.clone(),
            self.options.processing,
        )?);
        format.buffering = self
            .stream
            .as_ref()
            .expect("rebuilt input stream")
            .buffering();
        self.capture.shared.set_device_format(format);
        self.consecutive_rebuilds = consecutive_rebuilds;
        self.last_rebuild = Some(now);
        Ok(())
    }
}

/// Open the device on the thread that keeps the stream, preferring
/// `sample_rate` so no resampling is needed when the device supports it.
pub(super) fn open(
    options: &AudioInputOptions,
    clock: Arc<DspClock>,
    sample_rate: u32,
    memory: &acacia_audio_core::AudioMemory,
) -> Result<Opened, AudioError> {
    let options = options.clone();
    let memory = memory.clone();
    let (owner, (reader, device), _) = ThreadOwner::spawn_event_service(
        "acacia-audio-input",
        move || {
            let session = crate::session::Session::for_clock(&clock).clone();
            let watch = session.watch();
            session.ensure_platform()?;
            if session.suspended() {
                return Err(AudioError::Device(
                    "cannot open capture while the audio session is suspended".into(),
                ));
            }
            #[cfg(target_os = "ios")]
            let processing =
                super::ios::processing::Lease::open(options.processing, watch.sender(), &session)?;
            let open_capture = || {
                open_stream(
                    &options,
                    Arc::clone(&clock),
                    sample_rate,
                    watch.sender(),
                    &memory,
                )
            };
            #[cfg(target_os = "ios")]
            let (stream, reader, device, capture) =
                recovery::open_route_stable(&session, open_capture)?;
            #[cfg(not(target_os = "ios"))]
            let (stream, reader, device, capture) = open_capture()?;
            let events = watch.events.clone();
            let input = NativeInput {
                stream: Some(stream),
                device_epoch: capture.device_epoch(),
                resume_epoch: session.capture_epoch(),
                session,
                capture,
                options: options.clone(),
                preferred_rate: sample_rate,
                last_rebuild: None,
                consecutive_rebuilds: 0,
                retry: recovery::Retry::default(),
                #[cfg(target_os = "ios")]
                _processing: processing,
                _watch: watch,
            };
            Ok((input, (reader, device), events))
        },
        |_, (): ()| {},
        |input, _| input.service(),
        AudioError::Device,
    )?;
    Ok(Opened {
        owner,
        reader,
        device,
    })
}

fn device_error(error: impl std::fmt::Display) -> AudioError {
    AudioError::Device(error.to_string())
}

type StreamAndReader = (
    device::Stream,
    CaptureReader,
    DeviceFormat,
    Arc<port::CapturePort>,
);

fn open_stream(
    options: &AudioInputOptions,
    clock: Arc<DspClock>,
    sample_rate: u32,
    wake: crossbeam_channel::Sender<()>,
    memory: &acacia_audio_core::AudioMemory,
) -> Result<StreamAndReader, AudioError> {
    let (device, mut format, mut stream_config, sample_format) =
        select_device(options, sample_rate)?;
    let capacity_frames = options.capacity_frames(format.sample_rate)?;
    let session = crate::session::Session::for_clock(&clock).clone();
    let (writer, reader) = capture_ring(
        capacity_frames,
        usize::from(options.capture_channels(stream_config.channels)?),
        stream_config.sample_rate,
        clock,
        memory,
    )?;
    let capture = port::CapturePort::new(writer, options.source_channel, session, wake)?;
    let stream = device::open(
        &device,
        &mut stream_config,
        sample_format,
        capture.clone(),
        options.processing,
    )?;
    format.buffering = stream.buffering();
    capture.shared.set_device_format(format.clone());
    Ok((stream, reader, format, capture))
}

fn select_device(
    options: &AudioInputOptions,
    sample_rate: u32,
) -> Result<
    (
        cpal::Device,
        DeviceFormat,
        cpal::StreamConfig,
        cpal::SampleFormat,
    ),
    AudioError,
> {
    let host = acacia_audio_mixer::backend::host_for(None, options.device.as_deref())
        .map_err(AudioError::Device)?;
    let device = crate::devices::find_native_device(
        &host,
        crate::AudioDeviceKind::Input,
        options.device.as_deref(),
    )
    .map_err(AudioError::Device)?;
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
        select_stream_config(sample_rate, default_config, &supported).ok_or_else(|| {
            AudioError::Device(format!(
                "input device {name:?} has no supported PCM configuration"
            ))
        })?;
    let supported_buffer = *selected.buffer_size();
    let mut stream_config = selected.config();
    options.capture_channels(stream_config.channels)?;
    stream_config.buffer_size = if options.buffer_size == 0 {
        cpal::BufferSize::Default
    } else {
        requested_stream_buffer_size(options.buffer_size, supported_buffer)
    };
    let format = DeviceFormat {
        buffering: Default::default(),
        id,
        name,
        channels: stream_config.channels,
        sample_rate: stream_config.sample_rate,
    };
    Ok((device, format, stream_config, selected.sample_format()))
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

fn handle_stream_notice(
    shared: &acacia_audio_mixer::input::ring::CaptureShared,
    error: cpal::Error,
) {
    if matches!(
        error.kind(),
        cpal::ErrorKind::Xrun | cpal::ErrorKind::DeviceChanged
    ) {
        shared.report_host_discontinuity(error.kind() == cpal::ErrorKind::Xrun);
    }
}

#[cfg(test)]
#[path = "../tests/input/native_errors.rs"]
pub(crate) mod tests;
