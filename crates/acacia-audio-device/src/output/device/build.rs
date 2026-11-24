use super::*;
use acacia_audio_mixer::stream::diagnostics::AudioDiagnosticsInternal;
test_access! {

pub(in crate::output) fn build_stream(
    device: &OutputDevice,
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
    let failure = DeviceFailure::new(&consumer.memory).map_err(preparation_error)?;
    let error_flag = failure.clone();
    let error_consumer = consumer.clone();
    let channels = usize::from(config.channels);
    let sample_rate = config.sample_rate;
    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    let OutputDevice::Native(device) = device;
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    let device = match device {
        OutputDevice::Native(device) => device,
        OutputDevice::Phase(layout) => {
            return super::phase::build(config, consumer, layout, port, epoch, failure);
        }
    };
    let mut adapter = convert::FormatAdapter::new(
        consumer.format,
        acacia_audio_mixer::pcm::AudioPcmFormat {
            channels: config.channels,
            sample_rate,
        },
        &consumer.mix_layout,
        &consumer.memory,
    )
    .map_err(preparation_error)?;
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
        error_flag.failed.store(true, Ordering::Release);
        error_consumer.report_error(port);
    };
    #[cfg(not(any(target_os = "ios", target_arch = "wasm32")))]
    let stream = {
        let mut pcm = crate::device_pcm::DevicePcm::new(
            config.channels,
            sample_format,
            Some(&consumer.memory),
        )
        .map_err(preparation_error)?;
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
            acacia_audio_mixer::backend::stream_creation_timeout(device),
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
        super::super::web_stream::Stream::open(config, render, on_error)?
    };
    Ok(DeviceStream {
        requested_frames: match config.buffer_size {
            cpal::BufferSize::Fixed(frames) => Some(frames),
            cpal::BufferSize::Default => None,
        },
        stream: Some(PlatformStream::Native(stream)),
        port,
        epoch,
        failure,
        #[cfg(not(target_arch = "wasm32"))]
        source_frames,
    })
}
}

pub(super) fn preparation_error(error: acacia_audio_core::AudioError) -> cpal::Error {
    let kind = if matches!(
        error,
        acacia_audio_core::AudioError::InvalidParameter { .. }
    ) {
        cpal::ErrorKind::UnsupportedConfig
    } else {
        cpal::ErrorKind::BackendError
    };
    cpal::Error::with_message(kind, error.to_string())
}
