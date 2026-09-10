use std::sync::mpsc::{sync_channel, SyncSender};
use std::thread::JoinHandle;

use super::{
    AudioConfig, AudioDiagnostics, AudioOutputStream, AudioRuntimeControl, OutputResources,
};

pub(crate) struct OutputLifetime {
    stop: Option<SyncSender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl OutputLifetime {
    pub(crate) fn open(
        config: &AudioConfig,
        diagnostics: AudioDiagnostics,
        control: AudioRuntimeControl,
    ) -> Result<(Self, OutputResources), String> {
        let config = config.clone();
        Self::spawn(move || AudioOutputStream::open(&config, diagnostics, control))
    }

    fn spawn<T: 'static, R: Send + 'static>(
        initialize: impl FnOnce() -> Result<(T, R), String> + Send + 'static,
    ) -> Result<(Self, R), String> {
        let (ready_tx, ready_rx) = sync_channel(1);
        let (stop, stopped) = sync_channel(1);
        let thread = std::thread::Builder::new()
            .name("acacia-audio-output".into())
            .spawn(move || match initialize() {
                Ok((output, resources)) => {
                    if ready_tx.send(Ok(resources)).is_ok() {
                        let _ = stopped.recv();
                    }
                    drop(output);
                }
                Err(error) => {
                    let _ = ready_tx.send(Err(error));
                }
            })
            .map_err(|error| error.to_string())?;
        let owner = Self {
            stop: Some(stop),
            thread: Some(thread),
        };
        let resources = ready_rx
            .recv()
            .map_err(|_| "audio output owner stopped during initialization".to_string())??;
        Ok((owner, resources))
    }
}

impl Drop for OutputLifetime {
    fn drop(&mut self) {
        self.stop.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    struct ThreadBound {
        thread: std::thread::ThreadId,
        dropped: Arc<AtomicBool>,
        _not_send: Rc<()>,
    }

    impl Drop for ThreadBound {
        fn drop(&mut self) {
            assert_eq!(self.thread, std::thread::current().id());
            self.dropped.store(true, Ordering::Release);
        }
    }

    #[test]
    fn owner_releases_thread_bound_resource_before_shutdown_returns() {
        let dropped = Arc::new(AtomicBool::new(false));
        let observed = Arc::clone(&dropped);
        let (owner, thread) = OutputLifetime::spawn(move || {
            let thread = std::thread::current().id();
            Ok((
                ThreadBound {
                    thread,
                    dropped,
                    _not_send: Rc::new(()),
                },
                thread,
            ))
        })
        .unwrap();
        assert_ne!(thread, std::thread::current().id());
        assert!(!observed.load(Ordering::Acquire));
        drop(owner);
        assert!(observed.load(Ordering::Acquire));
    }

    #[test]
    fn failed_initialization_returns_its_error_and_releases_partial_resources() {
        let dropped = Arc::new(AtomicBool::new(false));
        let observed = Arc::clone(&dropped);
        let result = OutputLifetime::spawn::<ThreadBound, ()>(move || {
            let _partial = ThreadBound {
                thread: std::thread::current().id(),
                dropped,
                _not_send: Rc::new(()),
            };
            Err("device unavailable".into())
        });
        assert!(matches!(result, Err(error) if error == "device unavailable"));
        assert!(observed.load(Ordering::Acquire));
    }

    #[test]
    #[ignore = "requires a real default audio output device"]
    fn repeated_device_ownership_stops_callbacks_and_releases_playing_sources() {
        check_device_cycles(512, false);
    }

    #[test]
    #[ignore = "requires a default output device supporting 256-frame buffers"]
    fn instrument_buffers_bound_command_lead_and_meet_output_deadlines() {
        check_device_cycles(256, true);
    }

    fn check_device_cycles(buffer_size: u32, check_deadlines: bool) {
        use crate::state::RuntimeAudioCommand;
        use crate::{AudioCommand, VoiceId, VoiceSource, VoiceStart};
        use std::time::Duration;

        for cycle in 0..3 {
            let config = AudioConfig {
                buffer_size,
                physical_voices: 2,
                ..Default::default()
            };
            let diagnostics = AudioDiagnostics::default();
            let control = AudioRuntimeControl::new();
            let generation = control.begin_generation();
            let (owner, resources) = OutputLifetime::open(&config, diagnostics.clone(), control)
                .expect("open the default device on its owner thread");
            let samples: Arc<[f32]> = vec![0.0; 96_000].into();
            let weak = Arc::downgrade(&samples);
            let monitor = crate::VoiceMonitor::default();
            let submitted = resources.clock.current_samples();
            resources
                .commands
                .try_send(RuntimeAudioCommand {
                    generation,
                    command: AudioCommand::PlayVoice {
                        voice_id: VoiceId(1),
                        source: VoiceSource::Buffer,
                        clip_data: samples,
                        clip_sample_rate: 48_000,
                        clip_channels: 1,
                        start: VoiceStart {
                            monitor: Some(monitor.clone()),
                            ..Default::default()
                        },
                    },
                })
                .unwrap();
            std::thread::sleep(Duration::from_millis(150));
            assert!(resources.clock.current_samples() > 0);
            assert_eq!(monitor.read().state, crate::PlaybackState::Playing);
            let latency = monitor.read().dsp_sample.saturating_sub(submitted);
            drop(owner);
            let stopped = resources.clock.current_samples();
            std::thread::sleep(Duration::from_millis(30));
            assert_eq!(resources.clock.current_samples(), stopped);
            assert!(
                weak.upgrade().is_none(),
                "shutdown must release the active clip"
            );
            eprintln!(
                "device cycle {cycle}: requested {buffer_size} frames, {} Hz, {stopped} samples, command lead {latency} samples, {:?}",
                resources.clock.sample_rate(),
                diagnostics.snapshot()
            );
            if check_deadlines {
                assert!(
                    latency <= u64::from(buffer_size) * 2,
                    "command exceeded two output buffers"
                );
                assert_eq!(
                    diagnostics.snapshot().callback_deadline_misses,
                    0,
                    "output missed a deadline"
                );
                assert_eq!(
                    diagnostics.snapshot().output_underrun_frames,
                    0,
                    "output ran out of PCM"
                );
            }
        }
    }
}
