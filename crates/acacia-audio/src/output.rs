use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
use std::time::Instant;

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
use std::rc::Rc;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
use wasm_bindgen::{closure::Closure, JsCast};

use crate::config::AudioConfig;
use crate::mixer::diagnostics::AudioDiagnostics;
use crate::mixer::limits::RenderLimits;
use crate::mixer::reclaim::reclaim_channel;
use crate::mixer::reclaim::ReclaimReceiver;
use crate::mixer::MixerEngine;
use crate::state::{AudioRuntimeControl, RuntimeAudioCommand};
use crate::transport::{runtime_channel, RuntimeReceiver, RuntimeSender};

pub(crate) struct OutputResources {
    pub(crate) clock: std::sync::Arc<crate::DspClock>,
    pub(crate) commands: RuntimeSender,
    pub(crate) reclaims: ReclaimReceiver,
}

static AUDIO_ERROR_FLAG: AtomicBool = AtomicBool::new(false);
const MAX_COMMANDS_PER_CALLBACK: usize = 256;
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

/// Holds the cpal output stream and keeps it alive.
///
/// `cpal::Stream` is intentionally not `Send + Sync`, so this type cannot
/// implement `Resource`. The plugin installs it as a leaked process-lifetime
/// handle so output cannot stop when the setup thread exits.
pub struct AudioOutputStream {
    _stream: cpal::Stream,
    web_autoplay_resumed: AtomicBool,
}

/// Native streams start inside `open`; the web stream only starts once a user
/// gesture resumes the browser `AudioContext`, so its flag starts false.
fn autoplay_resumed_at_open() -> bool {
    !cfg!(all(target_arch = "wasm32", target_os = "unknown"))
}

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
struct WebAudioOutputLifetime {
    _output: Rc<AudioOutputStream>,
    _activation_listeners: Vec<Closure<dyn FnMut(web_sys::Event)>>,
}

impl std::fmt::Debug for AudioOutputStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioOutputStream")
            .field("active", &true)
            .finish()
    }
}

fn requested_stream_buffer_size(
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

fn select_f32_output_config(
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

fn should_retry_with_default(err: &cpal::Error) -> bool {
    err.kind() == cpal::ErrorKind::UnsupportedConfig
}

#[allow(clippy::too_many_arguments)]
fn build_output_attempt(
    device: &cpal::Device,
    stream_config: cpal::StreamConfig,
    config: &AudioConfig,
    max_callback_frames: usize,
    diagnostics: AudioDiagnostics,
    runtime_control: AudioRuntimeControl,
) -> Result<(cpal::Stream, OutputResources), cpal::Error> {
    let (command_tx, mut command_rx) = runtime_channel(config.command_queue_capacity);
    let (reclaim_tx, reclaim_rx) = reclaim_channel(config.physical_voices as usize);
    let sample_rate = stream_config.sample_rate;
    let channels = stream_config.channels as usize;
    let mut mixer_config = config.clone();
    mixer_config.sample_rate = sample_rate;
    let mut mixer = MixerEngine::new_realtime(&mixer_config, diagnostics.clone(), reclaim_tx);
    mixer.prepare_render(
        RenderLimits::new(max_callback_frames, channels),
        sample_rate,
    );
    runtime_control.set_render_resources(&mixer);
    let clock = mixer.clock_handle();
    let mut active_generation = 0;
    let mut pending_command = None;

    let stream = device.build_output_stream(
        stream_config,
        move |data: &mut [f32], _info: &cpal::OutputCallbackInfo| {
            #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
            let callback_start = web_callback_time_millis();
            #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
            let callback_start = Instant::now();
            drain_runtime_commands(
                &mut mixer,
                &mut command_rx,
                &runtime_control,
                &mut active_generation,
                &mut pending_command,
            );

            let frames = data.len() / channels;
            mixer.render(data, frames, channels, sample_rate);
            mixer.advance_clock(frames as u64);
            let buffer_duration = Duration::from_secs_f64(frames as f64 / f64::from(sample_rate));
            #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
            let callback_overran = callback_start
                .zip(web_callback_time_millis())
                .is_some_and(|(start, end)| end - start > buffer_duration.as_secs_f64() * 1_000.0);
            #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
            let callback_overran = callback_start.elapsed() > buffer_duration;
            if callback_overran {
                diagnostics.record_callback_overrun();
            }
        },
        |err| {
            eprintln!("audio stream error: {err}");
            AUDIO_ERROR_FLAG.store(true, Ordering::Release);
        },
        None,
    )?;

    Ok((
        stream,
        OutputResources {
            clock,
            commands: command_tx,
            reclaims: reclaim_rx,
        },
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
    for _ in 0..MAX_COMMANDS_PER_CALLBACK {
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
fn web_callback_time_millis() -> Option<f64> {
    web_sys::window()?.performance().map(|timer| timer.now())
}

impl AudioOutputStream {
    /// Open the default audio output device and build a cpal output stream.
    ///
    /// The audio callback drains commands from `command_rx`, renders the mixer
    /// graph into the output buffer, and advances the DSP clock.
    ///
    /// The `MixerEngine` is moved into the audio thread closure and is
    /// exclusively owned by it -- no Arc/Mutex needed.
    pub(crate) fn open(
        config: &AudioConfig,
        diagnostics: AudioDiagnostics,
        runtime_control: AudioRuntimeControl,
    ) -> Result<(Self, OutputResources), String> {
        let host = cpal::default_host();
        #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
        let host = web_output_host(host);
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
        let selected_config = select_f32_output_config(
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

        if selected_config.sample_rate() != config.sample_rate {
            eprintln!(
                "audio device does not support the configured f32 output rate of {} Hz; using the device default rate of {} Hz",
                config.sample_rate,
                selected_config.sample_rate()
            );
        }

        let sample_rate = selected_config.sample_rate();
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
        );
        let (stream, resources) = match first_attempt {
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

        Ok((
            Self {
                _stream: stream,
                web_autoplay_resumed: AtomicBool::new(autoplay_resumed_at_open()),
            },
            resources,
        ))
    }

    /// Whether output is running past the browser autoplay gate.
    ///
    /// Native streams start inside `open`, so this is true from construction;
    /// on the web it turns true once a user gesture has resumed the stream.
    pub fn web_autoplay_resumed(&self) -> bool {
        self.web_autoplay_resumed.load(Ordering::Acquire)
    }

    /// Keep this stream alive for the rest of the process.
    ///
    /// CPAL stream handles are not `Send + Sync`, so ECS resources and normal
    /// process-global containers cannot own them. Leaking this handle is the
    /// narrow process-lifetime ownership model that keeps playback alive after
    /// plugin setup returns.
    pub fn install_process_lifetime(self) {
        #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
        {
            install_web_process_lifetime(self);
            return;
        }

        #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
        let _ = Box::leak(Box::new(self));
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
    let (stream, resources) = AudioOutputStream::open(&config, diagnostics, runtime_control)
        .map_err(|err| {
            format!("default audio output device probe could not open and start: {err}")
        })?;
    let clock = &resources.clock;
    if clock.sample_rate() != AUDIO_OUTPUT_PROBE_SAMPLE_RATE {
        drop(stream);
        return Err(format!(
            "default audio output device does not support the required {} Hz probe rate (opened at {} Hz)",
            AUDIO_OUTPUT_PROBE_SAMPLE_RATE,
            clock.sample_rate()
        ));
    }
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

/// Keep the web output stream alive on the main thread and resume it on the
/// first user gesture.
///
/// The gesture listeners hold `Rc<AudioOutputStream>` and `wasm_bindgen`
/// `Closure`s, neither `Send`; they are registered on `window` and only run on
/// the main thread. None of it reaches the audio callback: the closure cpal
/// hands to the worklet thread is built in `build_output_attempt` and captures
/// only the mixer, the command receiver and two scalars, which cpal's
/// `Send + 'static` bound on `build_output_stream` proves on every target.
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
fn install_web_process_lifetime(output: AudioOutputStream) {
    let output = Rc::new(output);
    let mut activation_listeners = Vec::new();

    if let Some(window) = web_sys::window() {
        for event_name in ["pointerdown", "keydown"] {
            let output_for_event = Rc::clone(&output);
            let listener =
                Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
                    match output_for_event._stream.play() {
                        Ok(()) => {
                            if !output_for_event
                                .web_autoplay_resumed
                                .swap(true, Ordering::AcqRel)
                            {
                                web_sys::console::info_1(
                                    &"web audio output activated by user input".into(),
                                );
                            }
                        }
                        Err(err) => {
                            web_sys::console::error_1(
                                &format!("failed to activate web audio output: {err}").into(),
                            );
                            AUDIO_ERROR_FLAG.store(true, Ordering::Release);
                        }
                    }
                });
            if window
                .add_event_listener_with_callback(event_name, listener.as_ref().unchecked_ref())
                .is_ok()
            {
                activation_listeners.push(listener);
            }
        }
    }

    let _ = Box::leak(Box::new(WebAudioOutputLifetime {
        _output: output,
        _activation_listeners: activation_listeners,
    }));
}

impl Drop for AudioOutputStream {
    fn drop(&mut self) {
        let _ = self._stream.pause();
    }
}

#[cfg(test)]
#[path = "tests/output/mod.rs"]
mod tests;
