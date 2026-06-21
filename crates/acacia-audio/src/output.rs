use std::sync::atomic::{AtomicBool, Ordering};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use crossbeam_channel::Receiver;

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

impl std::fmt::Debug for AudioOutputStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioOutputStream")
            .field("active", &true)
            .finish()
    }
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

        let sample_rate = supported_config.sample_rate().0;
        let channels = supported_config.channels() as usize;
        let configured_callback_frames = config.buffer_size as usize;
        // Some CPAL backends cannot report the default callback size before
        // stream start. In that case this warms a conservative shape; render
        // still grows rather than underruns if the backend delivers more.
        let max_callback_frames = match *supported_config.buffer_size() {
            cpal::SupportedBufferSize::Range { max, .. } => (max as usize)
                .min(FALLBACK_MAX_CALLBACK_FRAMES)
                .max(configured_callback_frames),
            cpal::SupportedBufferSize::Unknown => {
                configured_callback_frames.max(FALLBACK_MAX_CALLBACK_FRAMES)
            }
        };

        // Build mixer state with the actual device sample rate
        let mut mixer_config = config.clone();
        mixer_config.sample_rate = sample_rate;
        let mut mixer = AudioMixerState::new_from_config(&mixer_config);
        mixer.prepare_render(
            max_callback_frames,
            channels,
            sample_rate,
            mixer_config.physical_voices as usize,
        );
        // Capture a shared handle to the DSP clock before the mixer moves into
        // the (non-Send-safe) cpal callback, so other threads can read it.
        let clock = mixer.clock_handle();

        let stream_config = cpal::StreamConfig {
            channels: channels as u16,
            sample_rate: cpal::SampleRate(sample_rate),
            buffer_size: cpal::BufferSize::Default,
        };

        AUDIO_ERROR_FLAG.store(false, Ordering::Release);

        let stream = device
            .build_output_stream(
                &stream_config,
                move |data: &mut [f32], _info: &cpal::OutputCallbackInfo| {
                    // Drain commands with a per-callback cap to avoid stalls.
                    let mut cmd_count = 0;
                    while let Ok(cmd) = command_rx.try_recv() {
                        mixer.apply_command(cmd);
                        cmd_count += 1;
                        if cmd_count >= MAX_COMMANDS_PER_CALLBACK {
                            break;
                        }
                    }

                    let frames = data.len() / channels;

                    // Render mixer graph into output buffer
                    mixer.render(data, frames, channels, sample_rate);

                    // Advance DSP clock
                    mixer.advance_clock(frames as u64);
                },
                |err| {
                    eprintln!("audio stream error: {err}");
                    AUDIO_ERROR_FLAG.store(true, Ordering::Release);
                },
                None,
            )
            .map_err(|e| format!("failed to build audio output stream: {e}"))?;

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
        let _ = Box::leak(Box::new(self));
    }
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
    #[ignore = "requires a real default audio output device"]
    fn audio_output_device_smoke_opens_default_stream() {
        let (_tx, rx) = crossbeam_channel::unbounded();
        let (stream, _clock) = AudioOutputStream::open(&AudioConfig::default(), rx)
            .expect("default audio output stream should open");
        std::thread::sleep(std::time::Duration::from_millis(50));
        drop(stream);
        assert!(!audio_has_error());
    }
}
