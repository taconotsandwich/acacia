use acacia_audio_mixer::mixer::state::MixerEngineInternal;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
use std::time::Instant;

use cpal::traits::DeviceTrait;
#[cfg(target_arch = "wasm32")]
use cpal::traits::HostTrait;

#[cfg(feature = "test-support")]
pub mod convert;

#[cfg(not(feature = "test-support"))]
mod convert;

#[cfg(feature = "test-support")]
pub mod device;

#[cfg(not(feature = "test-support"))]
mod device;

pub mod error;
pub use error::{OutputError, OutputProbeError};

pub mod mode;

#[cfg(any(target_os = "macos", target_os = "ios"))]
#[cfg(feature = "test-support")]
pub mod phase;

#[cfg(any(target_os = "macos", target_os = "ios"))]
#[cfg(not(feature = "test-support"))]
pub(crate) mod phase;

#[cfg(feature = "test-support")]
pub mod runtime;

#[cfg(not(feature = "test-support"))]
mod runtime;

pub use mode::OutputAccess;
pub use mode::OutputModeChange;

#[cfg(feature = "test-support")]
pub mod prepared;

#[cfg(not(feature = "test-support"))]
mod prepared;

#[cfg(feature = "test-support")]
pub mod selection;

#[cfg(not(feature = "test-support"))]
mod selection;

#[cfg(feature = "test-support")]
pub mod worker;

#[cfg(not(feature = "test-support"))]
pub(crate) mod worker;
use worker::RenderWorker;
#[cfg(all(any(test, feature = "test-support"), target_os = "macos"))]
pub(crate) use worker::configure_render_thread;

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
#[cfg(feature = "test-support")]
pub mod web;

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
#[cfg(not(feature = "test-support"))]
mod web;

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
#[cfg(feature = "test-support")]
pub mod web_stream;

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
#[cfg(not(feature = "test-support"))]
mod web_stream;
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
pub use web::OutputLifetime;
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
pub use web::WebOutputChange;
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
pub(crate) use web::resume_session as resume_web_session;

#[cfg(not(target_arch = "wasm32"))]
#[cfg(feature = "test-support")]
pub mod lifetime;

#[cfg(not(target_arch = "wasm32"))]
#[cfg(not(feature = "test-support"))]
mod lifetime;
#[cfg(not(target_arch = "wasm32"))]
pub use lifetime::{ThreadOwner, ThreadOwnerError};

#[cfg(all(not(target_arch = "wasm32"), any(test, feature = "benchmarks")))]
pub mod workload;

#[cfg(not(target_arch = "wasm32"))]
pub mod native;
#[cfg(not(target_arch = "wasm32"))]
pub use native::OutputLifetime;
#[cfg(not(target_arch = "wasm32"))]
pub use native::RecoveredOutput;

use crate::device_config::select_stream_config;
use crate::runtime_control::AudioRuntimeControl;
use acacia_audio_clock::DspClock;
use acacia_audio_clock::transport::{RuntimeReceiver, RuntimeSender, runtime_channel};
use acacia_audio_effects::cost::Stopwatch;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::mixer::reclaim::ReclaimReceiver;
use acacia_audio_mixer::mixer::reclaim::reclaim_channel;
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::state::RuntimeAudioCommand;
use acacia_audio_voice::stream::diagnostics::AudioDiagnostics;

/// The device an open output runs on and the format it delivers.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct AudioOutputFormat {
    pub buffering: acacia_audio_mixer::buffering::AudioStreamBuffering,
    pub backend: acacia_audio_mixer::backend::AudioBackend,
    /// The host's id of the device, as `AudioDeviceInfo::id` lists it;
    /// empty when the host reports none.
    pub device_id: String,
    pub device_name: String,
    pub sample_rate: u32,
    pub channels: u16,
}

impl AudioOutputFormat {
    pub fn new(
        buffering: acacia_audio_mixer::buffering::AudioStreamBuffering,
        backend: acacia_audio_mixer::backend::AudioBackend,
        device_id: impl Into<String>,
        device_name: impl Into<String>,
        sample_rate: u32,
        channels: u16,
    ) -> Self {
        Self {
            buffering,
            backend,
            device_id: device_id.into(),
            device_name: device_name.into(),
            sample_rate,
            channels,
        }
    }
}

pub struct OutputResources {
    pub clock: std::sync::Arc<acacia_audio_clock::DspClock>,
    pub commands: RuntimeSender<RuntimeAudioCommand>,
    pub reclaims: ReclaimReceiver,
    pub format: Option<AudioOutputFormat>,
}

const MAX_COMMANDS_PER_PUMP: usize = 256;
const FALLBACK_MAX_CALLBACK_FRAMES: usize = 4096;
pub const AUDIO_OUTPUT_PROBE_SAMPLE_RATE: u32 = 44_100;
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
const AUDIO_OUTPUT_PROBE_TIMEOUT: Duration = Duration::from_millis(750);
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
const AUDIO_OUTPUT_PROBE_POLL_INTERVAL: Duration = Duration::from_millis(10);

/// Returns true if the audio output stream has encountered an error.
pub fn audio_has_error() -> bool {
    device::has_error()
}

/// Open the output `config` names on the thread that will own it for its
/// lifetime. With `clock`, the stream counts on it instead of a new clock.
#[cfg(not(target_arch = "wasm32"))]
pub fn open_output(
    config: &AudioMixerSettings,
    diagnostics: AudioDiagnostics,
    control: AudioRuntimeControl,
    clock: Option<Arc<DspClock>>,
) -> Result<(OutputLifetime, OutputResources), OutputError> {
    OutputLifetime::open(config.clone(), diagnostics, control, clock)
}

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
pub fn open_output(
    config: &AudioMixerSettings,
    diagnostics: AudioDiagnostics,
    control: AudioRuntimeControl,
    clock: Option<Arc<DspClock>>,
) -> Result<(OutputLifetime, OutputResources), OutputError> {
    OutputLifetime::open(config, diagnostics, control, clock)
}

/// Holds the platform output registration and keeps its renderer alive.
///
/// `OutputLifetime` owns stream control on its creation thread. On iOS,
/// registrations share one native I/O unit on a dedicated owner thread.
pub struct AudioOutputStream {
    _stream: Option<device::DeviceStream>,
    consumer: Arc<device::DeviceConsumer>,
    access: Arc<OutputAccess>,
    renderer: Option<RenderWorker>,
    web_autoplay_resumed: std::sync::Arc<AtomicBool>,
}

/// Native streams start inside `open`; the web stream only starts once a user
/// gesture resumes the browser `AudioContext`, so its flag starts false.
fn autoplay_resumed_at_open() -> bool {
    !cfg!(all(target_arch = "wasm32", target_os = "unknown"))
}
#[cfg(any(
    any(test, feature = "test-support"),
    all(target_arch = "wasm32", target_os = "unknown")
))]
pub fn observe_web_output_clock(
    previous: &mut cpal::StreamInstant,
    current: cpal::StreamInstant,
    resumed: &AtomicBool,
) -> bool {
    // Both browser output paths read AudioContext.currentTime here. Unlike the
    // mixer's queued samples, that clock freezes while the context is suspended.
    let advancing = current > *previous;
    *previous = current;
    let was_advancing = resumed.swap(advancing, Ordering::AcqRel);
    advancing && !was_advancing
}

impl std::fmt::Debug for AudioOutputStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioOutputStream").field("active", &true).finish()
    }
}
pub(crate) fn requested_stream_buffer_size(requested: u32, supported: cpal::SupportedBufferSize) -> cpal::BufferSize {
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

fn warm_callback_frames(buffer_size: cpal::BufferSize, supported: cpal::SupportedBufferSize) -> usize {
    match buffer_size {
        cpal::BufferSize::Fixed(frames) => frames.max(1) as usize,
        cpal::BufferSize::Default => match supported {
            cpal::SupportedBufferSize::Range { max, .. } => (max as usize).clamp(1, FALLBACK_MAX_CALLBACK_FRAMES),
            cpal::SupportedBufferSize::Unknown => FALLBACK_MAX_CALLBACK_FRAMES,
        },
    }
}

pub(crate) fn should_retry_with_default(err: &cpal::Error) -> bool {
    err.kind() == cpal::ErrorKind::UnsupportedConfig
}

pub fn requires_rebuild(kind: cpal::ErrorKind) -> bool {
    !matches!(
        kind,
        cpal::ErrorKind::Xrun | cpal::ErrorKind::RealtimeDenied | cpal::ErrorKind::DeviceChanged
    )
}

struct BuiltOutput {
    stream: device::DeviceStream,
    resources: OutputResources,
    renderer: RenderWorker,
    consumer: Arc<device::DeviceConsumer>,
    access: Arc<OutputAccess>,
}

#[allow(clippy::too_many_arguments)]
fn build_output_attempt(
    device: &device::OutputDevice,
    stream_config: cpal::StreamConfig,
    sample_format: cpal::SampleFormat,
    config: &AudioMixerSettings,
    max_callback_frames: usize,
    diagnostics: AudioDiagnostics,
    runtime_control: AudioRuntimeControl,
    clock: Option<Arc<DspClock>>,
    format: &AudioOutputFormat,
) -> Result<BuiltOutput, cpal::Error> {
    let sample_rate = clock.as_ref().map_or(config.sample_rate, |clock| clock.sample_rate());
    let max_callback_frames = acacia_audio_core::resample::streaming_input_frames(
        max_callback_frames,
        1.0,
        f64::from(sample_rate),
        stream_config.sample_rate,
    );
    let prepared = runtime::prepare(
        runtime::OutputPlatform::current(Some(stream_config.sample_rate)),
        config,
        max_callback_frames,
        stream_config.channels as usize,
        diagnostics,
        runtime_control,
        clock,
    )
    .map_err(|error| cpal::Error::with_message(cpal::ErrorKind::BackendError, error.to_string()))?;
    let access = prepared.access;
    let consumer = access.consumer.clone();
    access.producer.lock().expect("new output renderer").pump();
    let stream = device::build_stream(device, stream_config, sample_format, consumer.clone())?;
    let format = AudioOutputFormat {
        buffering: stream.buffering(),
        ..format.clone()
    };
    #[cfg(not(target_arch = "wasm32"))]
    if sample_rate != stream_config.sample_rate || stream.source_frames > max_callback_frames {
        consumer
            .prepare_callback(
                &mut access.producer.lock().expect("new output renderer"),
                stream.source_frames,
            )
            .map_err(|error| cpal::Error::with_message(cpal::ErrorKind::BackendError, error.to_string()))?;
    }
    let renderer = RenderWorker::start(access.clone())?;
    Ok(BuiltOutput {
        stream,
        resources: OutputResources {
            clock: access.clock.clone(),
            commands: prepared.commands,
            reclaims: prepared.reclaims,
            format: Some(format),
        },
        renderer,
        consumer,
        access,
    })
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
    command_rx: &mut RuntimeReceiver<RuntimeAudioCommand>,
    runtime_control: &AudioRuntimeControl,
    active_generation: &mut u64,
    pending_command: &mut Option<RuntimeAudioCommand>,
) -> (usize, bool) {
    let mut applied = 0;
    let mut blocked_on_reclaim = false;
    synchronize_runtime_generation(mixer, runtime_control, active_generation);
    for _ in 0..MAX_COMMANDS_PER_PUMP {
        if !mixer.can_accept_command() {
            blocked_on_reclaim = true;
            break;
        }
        if let Some(update) = runtime_control.updates.take() {
            mixer.apply_runtime_update(command_rx, update, runtime_control.current_generation());
            applied += 1;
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
            blocked_on_reclaim = true;
            break;
        }
        applied += 1;
    }
    synchronize_runtime_generation(mixer, runtime_control, active_generation);
    (applied, blocked_on_reclaim)
}

impl AudioOutputStream {
    /// Open the output device `config` names, or the host default, and
    /// build a platform output stream. The mixer keeps its configured rate
    /// (or the inherited clock's rate) and converts at the device boundary.
    ///
    /// The renderer prepares PCM on a worker (or wake-driven single-shot turns
    /// on single-threaded web).
    /// The device callback copies prepared blocks and advances the public clock.
    pub(crate) fn open(
        config: &AudioMixerSettings,
        diagnostics: AudioDiagnostics,
        runtime_control: AudioRuntimeControl,
        clock: Option<Arc<DspClock>>,
    ) -> Result<(Self, OutputResources), OutputError> {
        let web_autoplay_resumed = std::sync::Arc::clone(&runtime_control.autoplay_resumed);
        if config.output_mode == acacia_audio_mixer::AudioOutputMode::Manual {
            let prepared = runtime::prepare(
                runtime::OutputPlatform::current(None),
                config,
                config.buffer_size as usize,
                2,
                diagnostics,
                runtime_control,
                clock,
            )?;
            let access = prepared.access;
            access.publish(acacia_audio_mixer::AudioOutputMode::Manual);
            let resources = OutputResources {
                clock: access.clock.clone(),
                commands: prepared.commands,
                reclaims: prepared.reclaims,
                format: None,
            };
            return Ok((
                Self {
                    _stream: None,
                    consumer: access.consumer.clone(),
                    access,
                    renderer: None,
                    web_autoplay_resumed,
                },
                resources,
            ));
        }
        let spec = device::DeviceSpec::select(config, None)?;
        let BuiltOutput {
            stream,
            resources,
            renderer,
            consumer,
            access,
        } = selection::build_selected(
            spec.selected,
            config.buffer_size,
            || spec.current_format(),
            |stream_config, sample_format, frames| {
                build_output_attempt(
                    &spec.device,
                    stream_config,
                    sample_format,
                    config,
                    frames,
                    diagnostics.clone(),
                    runtime_control.clone(),
                    clock.clone(),
                    &AudioOutputFormat {
                        buffering: Default::default(),
                        sample_rate: stream_config.sample_rate,
                        channels: stream_config.channels,
                        ..spec.format.clone()
                    },
                )
            },
        )?
        .0;

        stream.start(&consumer)?;
        access.publish(acacia_audio_mixer::AudioOutputMode::Realtime);

        web_autoplay_resumed.store(autoplay_resumed_at_open(), Ordering::Release);
        Ok((
            Self {
                _stream: Some(stream),
                consumer,
                access,
                renderer: Some(renderer),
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
pub fn probe_default_audio_output_device() -> Result<(), OutputProbeError> {
    let config = AudioMixerSettings::default().with_sample_rate(AUDIO_OUTPUT_PROBE_SAMPLE_RATE);
    let diagnostics = AudioDiagnostics::default();
    let runtime_control = AudioRuntimeControl::new(Default::default());
    runtime_control.begin_generation();
    let (stream, resources) =
        AudioOutputStream::open(&config, diagnostics, runtime_control, None).map_err(OutputProbeError::Open)?;
    let clock = &resources.clock;
    let initial_samples = clock.current_samples();
    let deadline = Instant::now() + AUDIO_OUTPUT_PROBE_TIMEOUT;

    loop {
        if audio_has_error() {
            drop(stream);
            return Err(OutputProbeError::StreamErrorBeforeClockAdvance);
        }

        let observed_samples = clock.current_samples();
        if observed_samples > initial_samples {
            drop(stream);
            return Ok(());
        }

        if Instant::now() >= deadline {
            drop(stream);
            return Err(OutputProbeError::ClockDidNotAdvance {
                timeout: AUDIO_OUTPUT_PROBE_TIMEOUT,
                initial_samples,
            });
        }

        std::thread::sleep(AUDIO_OUTPUT_PROBE_POLL_INTERVAL);
    }
}

/// Report that a synchronous output-device probe cannot run before Web Audio activation.
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
pub fn probe_default_audio_output_device() -> Result<(), OutputProbeError> {
    Err(OutputProbeError::WebActivationRequired)
}

impl Drop for AudioOutputStream {
    fn drop(&mut self) {
        self.consumer.begin_suspend();
        if let Some(stream) = &self._stream {
            stream.pause();
        }
        if let Some(renderer) = &mut self.renderer {
            renderer.shutdown();
        }
    }
}

#[cfg(test)]
#[path = "tests/output/mod.rs"]
pub(crate) mod tests;
