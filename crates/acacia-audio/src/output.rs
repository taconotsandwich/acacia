use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
use std::time::Instant;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
mod prepared;
mod worker;
use worker::{OutputStream, RenderWorker};
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
mod web;
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
pub(crate) use web::OutputLifetime;
#[cfg(not(target_arch = "wasm32"))]
mod lifetime;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use lifetime::ThreadOwner;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) type OutputLifetime = ThreadOwner;

use crate::clock::DspClock;
use crate::config::AudioConfig;
use crate::mixer::MixerEngine;
use crate::mixer::diagnostics::AudioDiagnostics;
use crate::mixer::reclaim::ReclaimReceiver;
use crate::mixer::reclaim::reclaim_channel;
use crate::state::{AudioRuntimeControl, RuntimeAudioCommand};
use crate::transport::{RuntimeReceiver, RuntimeSender, runtime_channel};

/// The device an open output runs on and the format it delivers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioOutputFormat {
    /// The host's id of the device, as `AudioDeviceInfo::id` lists it;
    /// empty when the host reports none.
    pub device_id: String,
    pub device_name: String,
    pub sample_rate: u32,
    pub channels: u16,
}

pub(crate) struct OutputResources {
    pub(crate) clock: std::sync::Arc<crate::DspClock>,
    pub(crate) commands: RuntimeSender,
    pub(crate) reclaims: ReclaimReceiver,
    pub(crate) format: AudioOutputFormat,
}

static AUDIO_ERROR_FLAG: AtomicBool = AtomicBool::new(false);
const MAX_COMMANDS_PER_PUMP: usize = 256;
const FALLBACK_MAX_CALLBACK_FRAMES: usize = 4096;
pub const AUDIO_OUTPUT_PROBE_SAMPLE_RATE: u32 = 44_100;
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
const AUDIO_OUTPUT_PROBE_TIMEOUT: Duration = Duration::from_millis(750);
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
const AUDIO_OUTPUT_PROBE_POLL_INTERVAL: Duration = Duration::from_millis(10);

/// Returns true if the audio output stream has encountered an error.
pub fn audio_has_error() -> bool {
    AUDIO_ERROR_FLAG.load(Ordering::Acquire)
}

/// Open the output `config` names on the thread that will own it for its
/// lifetime. With `clock`, the stream counts on it instead of a new clock.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn open_output(
    config: &AudioConfig,
    diagnostics: AudioDiagnostics,
    control: AudioRuntimeControl,
    clock: Option<Arc<DspClock>>,
) -> Result<(OutputLifetime, OutputResources), String> {
    let config = config.clone();
    ThreadOwner::spawn("acacia-audio-output", move || {
        AudioOutputStream::open(&config, diagnostics, control, clock)
    })
}

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
pub(crate) fn open_output(
    config: &AudioConfig,
    diagnostics: AudioDiagnostics,
    control: AudioRuntimeControl,
    clock: Option<Arc<DspClock>>,
) -> Result<(OutputLifetime, OutputResources), String> {
    OutputLifetime::open(config, diagnostics, control, clock)
}

/// Holds the cpal output stream and keeps it alive.
///
/// `cpal::Stream` is intentionally not `Send + Sync`, so this type cannot
/// implement `Resource`. `OutputLifetime` owns it on its creation thread.
pub struct AudioOutputStream {
    _stream: OutputStream,
    renderer: RenderWorker,
    web_autoplay_resumed: std::sync::Arc<AtomicBool>,
}

/// Native streams start inside `open`; the web stream only starts once a user
/// gesture resumes the browser `AudioContext`, so its flag starts false.
fn autoplay_resumed_at_open() -> bool {
    !cfg!(all(target_arch = "wasm32", target_os = "unknown"))
}

#[cfg(any(test, all(target_arch = "wasm32", target_os = "unknown")))]
fn observe_web_output_clock(
    previous: &mut cpal::StreamInstant,
    current: cpal::StreamInstant,
    resumed: &AtomicBool,
) -> bool {
    // Both CPAL web backends read AudioContext.currentTime here. Unlike the
    // mixer's queued samples, that clock freezes while the context is suspended.
    let advancing = current > *previous;
    *previous = current;
    let was_advancing = resumed.swap(advancing, Ordering::AcqRel);
    advancing && !was_advancing
}

impl std::fmt::Debug for AudioOutputStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioOutputStream")
            .field("active", &true)
            .finish()
    }
}

pub(crate) fn requested_stream_buffer_size(
    requested: u32,
    supported: cpal::SupportedBufferSize,
) -> cpal::BufferSize {
    let requested = requested.max(1);
    match supported {
        cpal::SupportedBufferSize::Range { min, max } if min <= max => {
            cpal::BufferSize::Fixed(requested.clamp(min, max))
        }
        cpal::SupportedBufferSize::Range { .. } | cpal::SupportedBufferSize::Unknown => {
            cpal::BufferSize::Fixed(requested)
        }
    }
}

fn f32_config_at_rate(
    supported_configs: &[cpal::SupportedStreamConfigRange],
    sample_rate: cpal::SampleRate,
    preferred_channels: cpal::ChannelCount,
) -> Option<cpal::SupportedStreamConfig> {
    supported_configs
        .iter()
        .copied()
        .filter(|config| config.sample_format() == cpal::SampleFormat::F32)
        .filter_map(|config| config.try_with_sample_rate(sample_rate))
        .min_by_key(|config| config.channels() != preferred_channels)
}

/// The f32 configuration closest to the request, for either direction: the
/// requested rate with the default channel count, else the device default
/// when it is f32, else f32 at the default rate.
pub(crate) fn select_f32_stream_config(
    requested_sample_rate: cpal::SampleRate,
    default_config: cpal::SupportedStreamConfig,
    supported_configs: &[cpal::SupportedStreamConfigRange],
) -> Option<cpal::SupportedStreamConfig> {
    f32_config_at_rate(
        supported_configs,
        requested_sample_rate,
        default_config.channels(),
    )
    .or_else(|| {
        (default_config.sample_format() == cpal::SampleFormat::F32).then_some(default_config)
    })
    .or_else(|| {
        f32_config_at_rate(
            supported_configs,
            default_config.sample_rate(),
            default_config.channels(),
        )
    })
}

fn warm_callback_frames(
    buffer_size: cpal::BufferSize,
    supported: cpal::SupportedBufferSize,
) -> usize {
    match buffer_size {
        cpal::BufferSize::Fixed(frames) => frames.max(1) as usize,
        cpal::BufferSize::Default => match supported {
            cpal::SupportedBufferSize::Range { max, .. } => {
                (max as usize).clamp(1, FALLBACK_MAX_CALLBACK_FRAMES)
            }
            cpal::SupportedBufferSize::Unknown => FALLBACK_MAX_CALLBACK_FRAMES,
        },
    }
}

fn stream_error(err: cpal::Error) {
    eprintln!("audio stream error: {err}");
    AUDIO_ERROR_FLAG.store(true, Ordering::Release);
}

pub(crate) fn should_retry_with_default(err: &cpal::Error) -> bool {
    err.kind() == cpal::ErrorKind::UnsupportedConfig
}

/// The device `requested` names by its `AudioDeviceInfo::id`, or the host
/// default when it names none.
#[cfg(not(target_arch = "wasm32"))]
fn find_output_device(host: &cpal::Host, requested: Option<&str>) -> Result<cpal::Device, String> {
    use std::str::FromStr;

    match requested {
        Some(id) => {
            let parsed = cpal::DeviceId::from_str(id)
                .map_err(|error| format!("output device {id:?}: {error}"))?;
            host.device_by_id(&parsed)
                .ok_or_else(|| format!("output device {id:?} is not present"))
        }
        None => host
            .default_output_device()
            .ok_or_else(|| "no default audio output device found".to_string()),
    }
}

#[allow(clippy::too_many_arguments)]
fn build_output_attempt(
    device: &cpal::Device,
    stream_config: cpal::StreamConfig,
    config: &AudioConfig,
    max_callback_frames: usize,
    diagnostics: AudioDiagnostics,
    runtime_control: AudioRuntimeControl,
    clock: Option<Arc<DspClock>>,
    format: &AudioOutputFormat,
) -> Result<(OutputStream, OutputResources, RenderWorker), cpal::Error> {
    let (command_tx, command_rx) = runtime_channel(config.command_queue_capacity);
    let (reclaim_tx, reclaim_rx) = reclaim_channel(config.physical_voices as usize);
    let sample_rate = stream_config.sample_rate;
    let channels = stream_config.channels as usize;
    let mut mixer_config = config.clone();
    mixer_config.sample_rate = sample_rate;
    mixer_config.validate().map_err(|error| {
        cpal::Error::with_message(cpal::ErrorKind::UnsupportedConfig, error.to_string())
    })?;
    let mut mixer = MixerEngine::new_realtime(&mixer_config, diagnostics.clone(), reclaim_tx);
    if let Some(clock) = clock {
        // The stream keeps counting where the output it replaces stopped.
        mixer.clock = clock;
    }
    let (producer, mut consumer, clock) = prepared::RenderProducer::new(
        mixer,
        command_rx,
        reclaim_rx.clone(),
        runtime_control,
        &mixer_config,
        max_callback_frames,
        channels,
    );

    // Start rendering first: on the web worklet host the device stream may only
    // start its own wasm thread once the worker's thread start has finished.
    let renderer = RenderWorker::start(producer)?;
    let stream = renderer.build_stream(
        device,
        stream_config,
        move |data: &mut [f32], _info: &cpal::OutputCallbackInfo| {
            #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
            let callback_start = web_callback_time_millis();
            #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
            let callback_start = Instant::now();
            let frames = data.len() / channels;
            let missing = consumer.render(data);
            let buffer_duration = Duration::from_secs_f64(frames as f64 / f64::from(sample_rate));
            #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
            let callback_overran = web_callback_time_millis() - callback_start
                > buffer_duration.as_secs_f64() * 1_000.0;
            #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
            let callback_overran = callback_start.elapsed() > buffer_duration;
            if callback_overran {
                diagnostics.record_callback_deadline_miss();
            }
            diagnostics.record_output_underrun(missing as u64);
        },
    )?;
    Ok((
        stream,
        OutputResources {
            clock,
            commands: command_tx,
            reclaims: reclaim_rx,
            format: format.clone(),
        },
        renderer,
    ))
}

fn synchronize_runtime_generation(
    mixer: &mut MixerEngine,
    runtime_control: &AudioRuntimeControl,
    active_generation: &mut u64,
) {
    let requested = runtime_control.current_generation();
    if requested == *active_generation {
        return;
    }
    mixer.reset_runtime_generation();
    *active_generation = requested;
}

fn drain_runtime_commands(
    mixer: &mut MixerEngine,
    command_rx: &mut RuntimeReceiver,
    runtime_control: &AudioRuntimeControl,
    active_generation: &mut u64,
    pending_command: &mut Option<RuntimeAudioCommand>,
) {
    synchronize_runtime_generation(mixer, runtime_control, active_generation);
    for _ in 0..MAX_COMMANDS_PER_PUMP {
        if !mixer.can_accept_command() {
            break;
        }
        if let Some(update) = runtime_control.updates.take() {
            mixer.apply_runtime_update(command_rx, update, runtime_control.current_generation());
            continue;
        }
        let Some(queued) = pending_command.take().or_else(|| command_rx.pop().ok()) else {
            break;
        };
        synchronize_runtime_generation(mixer, runtime_control, active_generation);
        let result = if queued.generation == *active_generation {
            mixer.apply_command(queued.command)
        } else {
            mixer.reclaim_command(queued.command)
        };
        if let Err(command) = result {
            *pending_command = Some(RuntimeAudioCommand {
                generation: queued.generation,
                command,
            });
            break;
        }
    }
    synchronize_runtime_generation(mixer, runtime_control, active_generation);
}

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
fn web_callback_time_millis() -> f64 {
    // Worklets have no Window, and the AudioWorkletGlobalScope of the pinned
    // Chrome for Testing 157 has no performance.now(). There the callback reads
    // the coarser Date clock, so the overrun diagnostic has millisecond
    // resolution.
    audio_callback_now()
}

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
#[wasm_bindgen::prelude::wasm_bindgen(
    inline_js = "export function audio_callback_now() { return globalThis.performance?.now() ?? Date.now(); }"
)]
unsafe extern "C" {
    fn audio_callback_now() -> f64;
}

impl AudioOutputStream {
    /// Open the output device `config` names, or the host default, and
    /// build a cpal output stream. With `clock`, the stream counts on it
    /// and the device has to run at its rate.
    ///
    /// The renderer prepares PCM on a worker (a main-thread timer on web).
    /// The device callback copies prepared blocks and advances the public clock.
    pub(crate) fn open(
        config: &AudioConfig,
        diagnostics: AudioDiagnostics,
        runtime_control: AudioRuntimeControl,
        clock: Option<Arc<DspClock>>,
    ) -> Result<(Self, OutputResources), String> {
        let web_autoplay_resumed = std::sync::Arc::clone(&runtime_control.autoplay_resumed);
        let host = cpal::default_host();
        #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
        let host = web_output_host(host);
        #[cfg(not(target_arch = "wasm32"))]
        let device = find_output_device(&host, config.output_device.as_deref())?;
        #[cfg(target_arch = "wasm32")]
        let device = host
            .default_output_device()
            .ok_or_else(|| "no default audio output device found".to_string())?;

        let supported_config = device
            .default_output_config()
            .map_err(|e| format!("failed to get default output config: {e}"))?;

        let supported_configs = match device.supported_output_configs() {
            Ok(configs) => configs.collect::<Vec<_>>(),
            Err(err) => {
                eprintln!(
                    "failed to query supported audio output configurations; using the device default: {err}"
                );
                Vec::new()
            }
        };
        let selected_config = select_f32_stream_config(
            config.sample_rate,
            supported_config,
            &supported_configs,
        )
        .ok_or_else(|| {
            format!(
                "default audio output device has no f32 configuration at the requested {} Hz or default {} Hz rate (default sample format is {:?})",
                config.sample_rate,
                supported_config.sample_rate(),
                supported_config.sample_format()
            )
        })?;

        let sample_rate = selected_config.sample_rate();
        let format = AudioOutputFormat {
            device_id: device.id().map(|id| id.to_string()).unwrap_or_default(),
            device_name: device.description().map_or_else(
                |_| device.to_string(),
                |description| description.name().to_owned(),
            ),
            sample_rate,
            channels: selected_config.channels(),
        };
        if let Some(clock) = &clock
            && clock.sample_rate() != sample_rate
        {
            return Err(format!(
                "output device {:?} runs at {sample_rate} Hz but the audio clock counts at {} Hz",
                format.device_name,
                clock.sample_rate()
            ));
        }
        if sample_rate != config.sample_rate {
            eprintln!(
                "audio device does not support the configured f32 output rate of {} Hz; using the device default rate of {} Hz",
                config.sample_rate, sample_rate
            );
        }

        let supported_buffer_size = *selected_config.buffer_size();
        let requested_buffer_size =
            requested_stream_buffer_size(config.buffer_size, supported_buffer_size);
        let requested_stream_config = cpal::StreamConfig {
            channels: selected_config.channels(),
            sample_rate,
            buffer_size: requested_buffer_size,
        };

        AUDIO_ERROR_FLAG.store(false, Ordering::Release);

        let first_attempt = build_output_attempt(
            &device,
            requested_stream_config,
            config,
            warm_callback_frames(requested_buffer_size, supported_buffer_size),
            diagnostics.clone(),
            runtime_control.clone(),
            clock.clone(),
            &format,
        );
        let (stream, resources, renderer) = match first_attempt {
            Ok(output) => output,
            Err(requested_err) if should_retry_with_default(&requested_err) => {
                let default_stream_config = cpal::StreamConfig {
                    buffer_size: cpal::BufferSize::Default,
                    ..requested_stream_config
                };
                match build_output_attempt(
                    &device,
                    default_stream_config,
                    config,
                    warm_callback_frames(cpal::BufferSize::Default, supported_buffer_size),
                    diagnostics,
                    runtime_control,
                    clock,
                    &format,
                ) {
                    Ok(output) => {
                        eprintln!(
                            "audio device rejected requested buffer size {requested_buffer_size:?}; using host default: {requested_err}"
                        );
                        output
                    }
                    Err(default_err) => {
                        return Err(format!(
                            "failed to build audio output stream with requested buffer ({requested_err}) and host default ({default_err})"
                        ));
                    }
                }
            }
            Err(err) => return Err(format!("failed to build audio output stream: {err}")),
        };

        #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
        stream
            .play()
            .map_err(|e| format!("failed to start audio stream: {e}"))?;

        #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
        web_sys::console::info_1(
            &format!(
                "audio output host {} at {sample_rate} Hz; waiting for user activation",
                host.id()
            )
            .into(),
        );

        web_autoplay_resumed.store(autoplay_resumed_at_open(), Ordering::Release);
        Ok((
            Self {
                _stream: stream,
                renderer,
                web_autoplay_resumed,
            },
            resources,
        ))
    }

    /// Whether output is running past the browser autoplay gate.
    ///
    /// Native streams start inside `open`, so this is true from construction;
    /// on the web it reflects AudioContext clock progress observed every 100 ms.
    pub fn web_autoplay_resumed(&self) -> bool {
        self.web_autoplay_resumed.load(Ordering::Acquire)
    }
}

/// Open and start the default audio output stream, then verify that its DSP clock advances.
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub fn probe_default_audio_output_device() -> Result<(), String> {
    let config = AudioConfig {
        sample_rate: AUDIO_OUTPUT_PROBE_SAMPLE_RATE,
        ..AudioConfig::default()
    };
    let diagnostics = AudioDiagnostics::default();
    let runtime_control = AudioRuntimeControl::new();
    runtime_control.begin_generation();
    let (stream, resources) = AudioOutputStream::open(&config, diagnostics, runtime_control, None)
        .map_err(|err| {
            format!("default audio output device probe could not open and start: {err}")
        })?;
    let clock = &resources.clock;
    let initial_samples = clock.current_samples();
    let deadline = Instant::now() + AUDIO_OUTPUT_PROBE_TIMEOUT;

    loop {
        if audio_has_error() {
            drop(stream);
            return Err(
                "default audio output device reported a stream error before its DSP clock advanced"
                    .to_string(),
            );
        }

        let observed_samples = clock.current_samples();
        if observed_samples > initial_samples {
            drop(stream);
            return Ok(());
        }

        if Instant::now() >= deadline {
            drop(stream);
            return Err(format!(
                "default audio output device DSP clock did not advance within {} ms (remained at {initial_samples} samples)",
                AUDIO_OUTPUT_PROBE_TIMEOUT.as_millis()
            ));
        }

        std::thread::sleep(AUDIO_OUTPUT_PROBE_POLL_INTERVAL);
    }
}

/// Report that a synchronous output-device probe cannot run before Web Audio activation.
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
pub fn probe_default_audio_output_device() -> Result<(), String> {
    Err("default audio output device probe requires native stream startup; Web Audio requires user activation".to_string())
}

/// Prefer cpal's AudioWorklet host when this build carries it.
///
/// cpal compiles that host only with its `audioworklet` feature (our
/// `web-worklet`) under the `atomics` target feature, and `cpal::default_host`
/// stays `webaudio` either way, so the worklet has to be asked for by id. Its
/// `Host::new` fails when the page is not cross-origin isolated, because the
/// worklet shares the wasm memory through a `SharedArrayBuffer`; the
/// main-thread `webaudio` host then keeps output alive with a warning.
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
fn web_output_host(default: cpal::Host) -> cpal::Host {
    #[cfg(all(feature = "web-worklet", target_feature = "atomics"))]
    match cpal::host_from_id(cpal::HostId::AudioWorklet) {
        Ok(host) => return host,
        Err(err) => web_sys::console::warn_1(
            &format!("audio worklet host unavailable, using the webaudio host: {err}").into(),
        ),
    }
    default
}

impl Drop for AudioOutputStream {
    fn drop(&mut self) {
        let _ = self._stream.pause();
        self.renderer.shutdown();
    }
}

#[cfg(test)]
#[path = "tests/output/mod.rs"]
mod tests;
