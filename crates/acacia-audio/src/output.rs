use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
use std::time::{Duration, Instant};

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
use std::{cell::Cell, rc::Rc};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use crossbeam_channel::Receiver;
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
use wasm_bindgen::{closure::Closure, JsCast};

use crate::command::AudioCommand;
use crate::config::AudioConfig;
use crate::mixer::AudioMixerState;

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

fn build_output_attempt(
    device: &cpal::Device,
    stream_config: cpal::StreamConfig,
    config: &AudioConfig,
    command_rx: Receiver<AudioCommand>,
    max_callback_frames: usize,
) -> Result<(cpal::Stream, std::sync::Arc<crate::clock::DspClock>), cpal::Error> {
    let sample_rate = stream_config.sample_rate;
    let channels = stream_config.channels as usize;
    let mut mixer_config = config.clone();
    mixer_config.sample_rate = sample_rate;
    let mut mixer = AudioMixerState::new_from_config(&mixer_config);
    mixer.prepare_render(
        max_callback_frames,
        channels,
        sample_rate,
        mixer_config.physical_voices as usize,
    );
    let clock = mixer.clock_handle();

    let stream = device.build_output_stream(
        stream_config,
        move |data: &mut [f32], _info: &cpal::OutputCallbackInfo| {
            let mut cmd_count = 0;
            while let Ok(cmd) = command_rx.try_recv() {
                mixer.apply_command(cmd);
                cmd_count += 1;
                if cmd_count >= MAX_COMMANDS_PER_CALLBACK {
                    break;
                }
            }

            let frames = data.len() / channels;
            mixer.render(data, frames, channels, sample_rate);
            mixer.advance_clock(frames as u64);
        },
        |err| {
            eprintln!("audio stream error: {err}");
            AUDIO_ERROR_FLAG.store(true, Ordering::Release);
        },
        None,
    )?;

    Ok((stream, clock))
}

impl AudioOutputStream {
    /// Open the default audio output device and build a cpal output stream.
    ///
    /// The audio callback drains commands from `command_rx`, renders the mixer
    /// graph into the output buffer, and advances the DSP clock.
    ///
    /// The `AudioMixerState` is moved into the audio thread closure and is
    /// exclusively owned by it -- no Arc/Mutex needed.
    pub fn open(
        config: &AudioConfig,
        command_rx: Receiver<AudioCommand>,
    ) -> Result<(Self, std::sync::Arc<crate::clock::DspClock>), String> {
        let host = cpal::default_host();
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
            command_rx.clone(),
            warm_callback_frames(requested_buffer_size, supported_buffer_size),
        );
        let (stream, clock) = match first_attempt {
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
                    command_rx,
                    warm_callback_frames(cpal::BufferSize::Default, supported_buffer_size),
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

        Ok((Self { _stream: stream }, clock))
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
    let (_command_tx, command_rx) = crossbeam_channel::unbounded();
    let config = AudioConfig {
        sample_rate: AUDIO_OUTPUT_PROBE_SAMPLE_RATE,
        ..AudioConfig::default()
    };
    let (stream, clock) = AudioOutputStream::open(&config, command_rx).map_err(|err| {
        format!("default audio output device probe could not open and start: {err}")
    })?;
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

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
fn install_web_process_lifetime(output: AudioOutputStream) {
    let output = Rc::new(output);
    let resumed = Rc::new(Cell::new(false));
    let mut activation_listeners = Vec::new();

    if let Some(window) = web_sys::window() {
        for event_name in ["pointerdown", "keydown"] {
            let output_for_event = Rc::clone(&output);
            let resumed_for_event = Rc::clone(&resumed);
            let listener =
                Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
                    match output_for_event._stream.play() {
                        Ok(()) => {
                            if !resumed_for_event.replace(true) {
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
