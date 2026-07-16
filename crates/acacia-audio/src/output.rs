use std::sync::atomic::{AtomicBool, Ordering};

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

        let sample_rate = supported_config.sample_rate();
        let supported_buffer_size = *supported_config.buffer_size();
        let requested_buffer_size =
            requested_stream_buffer_size(config.buffer_size, supported_buffer_size);
        let requested_stream_config = cpal::StreamConfig {
            channels: supported_config.channels(),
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
mod tests {
    use super::*;

    #[test]
    fn requested_buffer_size_uses_and_clamps_reported_range() {
        let supported = cpal::SupportedBufferSize::Range {
            min: 128,
            max: 1024,
        };

        assert_eq!(
            requested_stream_buffer_size(512, supported),
            cpal::BufferSize::Fixed(512)
        );
        assert_eq!(
            requested_stream_buffer_size(0, supported),
            cpal::BufferSize::Fixed(128)
        );
        assert_eq!(
            requested_stream_buffer_size(4096, supported),
            cpal::BufferSize::Fixed(1024)
        );
    }

    #[test]
    fn requested_buffer_size_honors_jack_singleton_range() {
        assert_eq!(
            requested_stream_buffer_size(
                512,
                cpal::SupportedBufferSize::Range {
                    min: 1024,
                    max: 1024,
                },
            ),
            cpal::BufferSize::Fixed(1024)
        );
    }

    #[test]
    fn requested_buffer_size_optimistically_uses_fixed_when_unknown() {
        assert_eq!(
            requested_stream_buffer_size(0, cpal::SupportedBufferSize::Unknown),
            cpal::BufferSize::Fixed(1)
        );
        assert_eq!(
            requested_stream_buffer_size(512, cpal::SupportedBufferSize::Unknown),
            cpal::BufferSize::Fixed(512)
        );
    }

    #[test]
    fn only_unsupported_config_retries_with_default() {
        assert!(should_retry_with_default(&cpal::Error::new(
            cpal::ErrorKind::UnsupportedConfig
        )));
        assert!(!should_retry_with_default(&cpal::Error::new(
            cpal::ErrorKind::DeviceBusy
        )));
    }

    #[test]
    fn warm_callback_capacity_is_exact_for_fixed_and_capped_for_default() {
        let unbounded = cpal::SupportedBufferSize::Range {
            min: 1,
            max: u32::MAX,
        };
        assert_eq!(
            warm_callback_frames(cpal::BufferSize::Fixed(8192), unbounded),
            8192
        );
        assert_eq!(
            warm_callback_frames(cpal::BufferSize::Default, unbounded),
            FALLBACK_MAX_CALLBACK_FRAMES
        );
        assert_eq!(
            warm_callback_frames(
                cpal::BufferSize::Default,
                cpal::SupportedBufferSize::Unknown,
            ),
            FALLBACK_MAX_CALLBACK_FRAMES
        );
    }

    #[test]
    #[ignore = "requires a real default audio output device"]
    fn audio_output_device_smoke_opens_default_stream() {
        let (_tx, rx) = crossbeam_channel::unbounded();
        let (stream, clock) = AudioOutputStream::open(&AudioConfig::default(), rx)
            .expect("default audio output stream should open");
        let started = std::time::Instant::now();
        std::thread::sleep(std::time::Duration::from_millis(250));
        let dsp_seconds = clock.current_seconds();
        drop(stream);
        assert!(
            dsp_seconds > 0.0,
            "audio callback must advance the DSP clock"
        );
        assert!(
            dsp_seconds <= started.elapsed().as_secs_f64() * 4.0,
            "DSP clock advanced implausibly fast: {dsp_seconds:.3}s"
        );
        assert!(!audio_has_error());
    }
}
