use std::ptr::NonNull;

use objc2_core_audio_types::AudioBufferList;

use super::super::phase::{HostTime, PlanarBuffer, Stream, audio_format, block};
use super::*;
use acacia_audio_mixer::stream::diagnostics::AudioDiagnosticsInternal;

pub(super) fn build(
    config: cpal::StreamConfig,
    consumer: Arc<DeviceConsumer>,
    layout: &acacia_audio_core::SpeakerLayout,
    port: u64,
    epoch: u64,
    failure: Arc<DeviceFailure>,
) -> Result<DeviceStream, cpal::Error> {
    let unsupported = |error| cpal::Error::with_message(cpal::ErrorKind::UnsupportedConfig, error);
    consumer.session.ensure_platform().map_err(|error| {
        cpal::Error::with_message(cpal::ErrorKind::BackendError, error.to_string())
    })?;
    let format = audio_format(config.sample_rate, layout).map_err(unsupported)?;
    let mut adapter = convert::FormatAdapter::with_layout(
        consumer.format,
        acacia_audio_mixer::pcm::AudioPcmFormat {
            channels: config.channels,
            sample_rate: config.sample_rate,
        },
        &consumer.mix_layout,
        layout,
        &consumer.memory,
    )
    .map_err(super::build::preparation_error)?;
    // PHASE chooses its callback size; this is conversion storage, not a claim
    // that the framework accepted the application's preferred buffer size.
    let source_frames = adapter.source_frames(FALLBACK_MAX_CALLBACK_FRAMES);
    let mut planar = PlanarBuffer::new(config.channels, 256, &consumer.memory)
        .map_err(super::build::preparation_error)?;
    let host_time = HostTime::new().map_err(unsupported)?;
    let on_failure = {
        let consumer = consumer.clone();
        let failure = failure.clone();
        move || {
            failure.failed.store(true, Ordering::Release);
            consumer.report_error(port);
        }
    };
    let memory = consumer.memory.clone();
    let callback = block(
        move |timestamp, frames, output| {
            let stopwatch = Stopwatch::start();
            // SAFETY: the callback block rejects null pointers, and PHASE keeps
            // the supplied buffer list valid for this invocation.
            let missing = unsafe {
                consumer.render_planar(
                    port,
                    &mut adapter,
                    &mut planar,
                    output,
                    frames,
                    host_time.delay(timestamp),
                )
            }?;
            if frames != 0
                && stopwatch.elapsed()
                    > Duration::from_secs_f64(f64::from(frames) / f64::from(config.sample_rate))
            {
                consumer.diagnostics.record_callback_deadline_miss();
            }
            consumer.diagnostics.record_output_underrun(missing as u64);
            // Silence is only a hint to PHASE. All buffers have already been filled.
            Ok(false)
        },
        on_failure.clone(),
        &memory,
    )
    .map_err(super::build::preparation_error)?;
    let stream = Stream::open(&format, &callback, on_failure, &memory)
        .map_err(|error| cpal::Error::with_message(cpal::ErrorKind::BackendError, error))?;
    Ok(DeviceStream {
        requested_frames: None,
        stream: Some(PlatformStream::Phase(stream)),
        port,
        epoch,
        failure,
        source_frames,
    })
}

impl DeviceConsumer {
    /// Renders the current playback into PHASE's planar buffers.
    ///
    /// # Safety
    ///
    /// `output` is the framework's complete writable planar buffer list.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::output::device) unsafe fn render_planar(
        &self,
        port: u64,
        adapter: &mut convert::FormatAdapter,
        planar: &mut PlanarBuffer,
        output: NonNull<AudioBufferList>,
        frames: u32,
        delay: Duration,
    ) -> Result<usize, ()> {
        let mut rendered = false;
        let mut result = Ok(0);
        let missing = self.with_current(port, frames as usize, |Playback { consumer, cursor }| {
            rendered = true;
            consumer.set_host_delay(delay);
            let phase = cursor.phase(consumer.generation());
            // SAFETY: forwarded from this function's own contract.
            result = unsafe {
                planar.output(output, frames, |pcm| adapter.render(consumer, cursor, pcm))
            };
            if result.is_ok() {
                adapter.request_frames(consumer, phase, frames as usize);
            }
            result.unwrap_or(0)
        });
        if !rendered {
            // SAFETY: forwarded from this function's own contract.
            unsafe {
                planar.output(output, frames, |pcm| {
                    pcm.fill(0.0);
                    0
                })
            }?;
        }
        result.map(|_| missing)
    }
}
