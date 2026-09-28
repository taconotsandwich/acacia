//! Microphone capture through a platform input stream on its owner thread.

use std::str::FromStr;
use std::sync::Arc;

#[cfg(not(target_os = "ios"))]
use cpal::traits::StreamTrait;
use cpal::traits::{DeviceTrait, HostTrait};

use crate::AudioError;
use crate::clock::DspClock;
use crate::output::{
    ThreadOwner, requested_stream_buffer_size, select_f32_stream_config, should_retry_with_default,
};

#[cfg(any(not(target_os = "ios"), test))]
use super::AudioTimestampSource;
use super::ring::{CaptureReader, CaptureWriter, capture_ring};
use super::timestamp::CaptureTimestamp;
use super::{AudioInputOptions, DeviceFormat, Opened};

pub(crate) mod convert;
mod device;
mod port;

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
    #[cfg(target_os = "ios")]
    processing: super::ios::processing::Lease,
    _watch: crate::session::Watch,
}

impl NativeInput {
    fn service(&mut self) {
        if self.capture.shared.lost() {
            return;
        }
        let epoch = self.session.device_epoch();
        if epoch != self.device_epoch {
            self.stream.take();
            self.device_epoch = epoch;
            self.last_rebuild = None;
            self.consecutive_rebuilds = 0;
        }
        if self.session.suspended() {
            if let Some(stream) = &self.stream {
                stream.apply_session(true);
            }
            return;
        }
        let resume_epoch = self.session.capture_epoch();
        let resumed = self.resume_epoch != resume_epoch;
        self.resume_epoch = resume_epoch;
        #[cfg(target_os = "ios")]
        if let Err(error) = self.processing.verify() {
            self.stream.take();
            self.capture.shared.report_lost(error.to_string());
            return;
        }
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
            self.capture.shared.report_lost(error);
            return;
        }
        if (self.stream.is_none() || self.capture.invalidated() || self.capture.terminal())
            && let Err(error) = self.rebuild()
        {
            if self.session.suspended() || self.device_epoch != self.session.device_epoch() {
                return;
            }
            self.capture
                .shared
                .report_lost(format!("input stream recovery: {error}"));
            return;
        }
        if let Some(stream) = &self.stream {
            stream.apply_session(false);
        }
    }

    fn rebuild(&mut self) -> Result<(), AudioError> {
        let now = std::time::Instant::now();
        self.consecutive_rebuilds = if self
            .last_rebuild
            .is_some_and(|last| now.duration_since(last).as_secs() < 1)
        {
            self.consecutive_rebuilds.saturating_add(1)
        } else {
            1
        };
        self.last_rebuild = Some(now);
        if self.consecutive_rebuilds > 3 {
            return Err(AudioError::Device(
                "input repeatedly invalidated during recovery".into(),
            ));
        }
        // Drop the old device before opening its replacement, while retaining
        // the writer, subscribers, monitor, counters and native PCM format.
        self.stream.take();
        let (device, format, mut config) = select_device(&self.options, self.preferred_rate)?;
        self.capture.shared.report_discontinuity(false);
        self.stream =
            Some(device::open(&device, &mut config, self.capture.clone()).map_err(device_error)?);
        self.capture.shared.set_device_format(format);
        Ok(())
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
            #[cfg(target_os = "ios")]
            let processing =
                super::ios::processing::Lease::open(options.processing, watch.sender())
                    .map_err(|error| error.to_string())?;
            let (stream, reader, device, capture) =
                open_stream(&options, clock, sample_rate, watch.sender())
                    .map_err(|error| error.to_string())?;
            #[cfg(target_os = "ios")]
            processing.verify().map_err(|error| error.to_string())?;
            let events = watch.events.clone();
            let mut input = NativeInput {
                stream: Some(stream),
                device_epoch: capture.device_epoch(),
                resume_epoch: session.capture_epoch(),
                session,
                capture,
                options: options.clone(),
                preferred_rate: sample_rate,
                last_rebuild: None,
                consecutive_rebuilds: 0,
                #[cfg(target_os = "ios")]
                processing,
                _watch: watch,
            };
            input.service();
            Ok((input, (reader, device), events))
        },
        |_, (): ()| {},
        |input, ()| input.service(),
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
) -> Result<StreamAndReader, AudioError> {
    let (device, format, mut stream_config) = select_device(options, sample_rate)?;
    let capacity_frames =
        (u64::from(options.latency_ms) * u64::from(format.sample_rate) / 1000).max(1) as usize;
    let session = clock.session.clone();
    let (writer, reader) = capture_ring(
        capacity_frames,
        usize::from(stream_config.channels),
        stream_config.sample_rate,
        clock,
    );
    let capture = port::CapturePort::new(writer, session, wake);
    capture.shared.set_device_format(format.clone());
    let stream =
        device::open(&device, &mut stream_config, capture.clone()).map_err(device_error)?;
    Ok((stream, reader, format, capture))
}

fn select_device(
    options: &AudioInputOptions,
    sample_rate: u32,
) -> Result<(cpal::Device, DeviceFormat, cpal::StreamConfig), AudioError> {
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
    Ok((device, format, stream_config))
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

fn handle_stream_notice(shared: &super::ring::CaptureShared, error: cpal::Error) {
    if matches!(
        error.kind(),
        cpal::ErrorKind::Xrun | cpal::ErrorKind::DeviceChanged
    ) {
        shared.report_host_discontinuity(error.kind() == cpal::ErrorKind::Xrun);
    }
}

#[cfg(test)]
#[path = "../tests/input/native_errors.rs"]
mod tests;
