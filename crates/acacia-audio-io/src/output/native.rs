use super::*;
use acacia_audio_mixer::AudioOutputMode;
use acacia_audio_mixer::config::output::AudioConfigOutputInternal;

enum SwitchRequest {
    Route(std::sync::mpsc::SyncSender<Option<acacia_audio_mixer::backend::DeviceRoute>>),
    Mode {
        mode: AudioOutputMode,
        config: AudioConfig,
        reply: std::sync::mpsc::SyncSender<Result<Option<OutputModeChange>, String>>,
    },
    Switch {
        config: AudioConfig,
        reply: std::sync::mpsc::SyncSender<Result<AudioOutputFormat, String>>,
    },
    Recover {
        config: AudioConfig,
        reply: std::sync::mpsc::SyncSender<Result<RecoveredOutput, String>>,
    },
}

pub struct RecoveredOutput {
    pub format: AudioOutputFormat,
    pub device: Option<String>,
}

pub struct OutputLifetime {
    _owner: ThreadOwner,
    requests: crossbeam_channel::Sender<SwitchRequest>,
    consumer: Arc<device::DeviceConsumer>,
}

struct NativeOutput {
    stream: AudioOutputStream,
    session: Arc<crate::session::Session>,
    device_epoch: u64,
    suspended: bool,
    current_config: AudioConfig,
}

impl NativeOutput {
    fn apply_session(&mut self) {
        let epoch = self.session.device_epoch();
        if let Some(stream) = &mut self.stream._stream
            && (self.device_epoch != epoch || stream.has_failed())
        {
            stream.retire(&self.stream.consumer);
        }
        self.device_epoch = epoch;
        let suspended = self.session.suspended();
        if self.suspended != suspended {
            if let Some(stream) = &self.stream._stream {
                stream.set_suspended(suspended, &self.stream.consumer);
            }
            self.suspended = suspended;
        }
    }

    fn switch_device(&mut self, config: &AudioConfig) -> Result<AudioOutputFormat, String> {
        let mut restore = false;
        if self.current_config.output_backend
            == Some(acacia_audio_mixer::backend::AudioBackend::Asio)
            && let Some(stream) = &mut self.stream._stream
        {
            restore = !stream.has_failed();
            // ASIO permits only one loaded driver. Release it before device
            // discovery, which itself opens candidate drivers for metadata.
            stream.retire(&self.stream.consumer);
        }
        match self.stream.switch_device(config) {
            Ok(format) => {
                self.current_config = selected_config(config, &format);
                Ok(format)
            }
            Err(error) if restore => match self.stream.switch_device(&self.current_config) {
                Ok(_) => Err(error),
                Err(restore) => Err(format!("{error}; previous output also failed: {restore}")),
            },
            Err(error) => Err(error),
        }
    }
}

fn selected_config(config: &AudioConfig, format: &AudioOutputFormat) -> AudioConfig {
    AudioConfig {
        output_backend: Some(format.backend),
        output_device: Some(format.device_id.clone()),
        sample_rate: format.sample_rate,
        ..config.clone()
    }
}

impl OutputLifetime {
    pub(super) fn open(
        config: AudioConfig,
        diagnostics: AudioDiagnostics,
        control: AudioRuntimeControl,
        clock: Option<Arc<DspClock>>,
    ) -> Result<(Self, OutputResources), String> {
        let (owner, (resources, consumer), requests) = ThreadOwner::spawn_event_service(
            "acacia-audio-output",
            move || {
                let (output, resources) =
                    AudioOutputStream::open(&config, diagnostics, control, clock)?;
                let consumer = output.consumer.clone();
                let session = crate::session::Session::for_clock(&resources.clock).clone();
                if config.output_mode == AudioOutputMode::Realtime {
                    session
                        .ensure_platform()
                        .map_err(|error| error.to_string())?;
                }
                let events = consumer.watch.events.clone();
                let current_config = resources
                    .format
                    .as_ref()
                    .map_or_else(|| config.clone(), |format| selected_config(&config, format));
                let output = NativeOutput {
                    device_epoch: output
                        ._stream
                        .as_ref()
                        .map_or_else(|| session.device_epoch(), |stream| stream.epoch),
                    // AudioOutputStream::open already started the device. AAudio
                    // rejects a second start unless it has first been paused.
                    suspended: false,
                    stream: output,
                    session,
                    current_config,
                };
                Ok((output, (resources, consumer), events))
            },
            |output: &mut NativeOutput, request: SwitchRequest| {
                output.apply_session();
                match request {
                    SwitchRequest::Route(reply) => {
                        let _ = reply.send(
                            output
                                .stream
                                ._stream
                                .as_ref()
                                .and_then(|stream| stream.route()),
                        );
                    }
                    SwitchRequest::Mode {
                        mode,
                        config,
                        reply,
                    } => {
                        let result = match mode {
                            AudioOutputMode::Manual => output.stream.enter_manual()
                                .map(|ready| ready.then_some(OutputModeChange { format: None })),
                            AudioOutputMode::Realtime => output.session.ensure_platform()
                                .map_err(|error| error.to_string())
                                .and_then(|()| {
                                    if output.session.suspended() {
                                        return Err("cannot open realtime output while the audio session is suspended".into());
                                    }
                                    output.switch_device(&config)
                                        .map(|format| Some(OutputModeChange { format: Some(format) }))
                                }),
                        };
                        let _ = reply.send(result);
                    }
                    SwitchRequest::Switch { config, reply } => {
                        let result = output
                            .session
                            .ensure_platform()
                            .map_err(|error| error.to_string())
                            .and_then(|()| {
                                if output.session.suspended() {
                                    Err("cannot switch output while the audio session is suspended"
                                        .into())
                                } else {
                                    output.switch_device(&config)
                                }
                            });
                        let _ = reply.send(result);
                    }
                    SwitchRequest::Recover { config, reply } => {
                        let result = if output.session.suspended() {
                            Err("cannot recover output while the audio session is suspended".into())
                        } else {
                            recover(&config, |config| output.switch_device(config))
                        };
                        let _ = reply.send(result);
                    }
                }
                output.apply_session();
            },
            |output, _| {
                output.apply_session();
                None
            },
            std::convert::identity::<String>,
        )?;
        Ok((
            Self {
                _owner: owner,
                requests,
                consumer,
            },
            resources,
        ))
    }

    pub fn switch_device(&self, config: &AudioConfig) -> Result<AudioOutputFormat, String> {
        let (reply, response) = std::sync::mpsc::sync_channel(1);
        self.requests
            .send(SwitchRequest::Switch {
                config: config.clone(),
                reply,
            })
            .map_err(|_| "audio output owner stopped".to_owned())?;
        response
            .recv()
            .map_err(|_| "audio output owner stopped during device switch".to_owned())?
    }

    pub fn current_route(&self) -> Option<acacia_audio_mixer::backend::DeviceRoute> {
        let (reply, response) = std::sync::mpsc::sync_channel(1);
        self.requests.send(SwitchRequest::Route(reply)).ok()?;
        response.recv().ok().flatten()
    }

    pub fn set_mode(
        &self,
        mode: AudioOutputMode,
        config: &AudioConfig,
    ) -> Result<Option<OutputModeChange>, String> {
        let (reply, response) = std::sync::mpsc::sync_channel(1);
        self.requests
            .send(SwitchRequest::Mode {
                mode,
                config: config.clone(),
                reply,
            })
            .map_err(|_| "audio output owner stopped".to_owned())?;
        response
            .recv()
            .map_err(|_| "audio output owner stopped during mode change".to_owned())?
    }

    pub fn has_error(&self) -> bool {
        self.consumer.has_error()
    }

    pub fn begin_recovery(
        &self,
        config: &AudioConfig,
    ) -> Result<std::sync::mpsc::Receiver<Result<RecoveredOutput, String>>, String> {
        let (reply, response) = std::sync::mpsc::sync_channel(1);
        self.requests
            .try_send(SwitchRequest::Recover {
                config: config.clone(),
                reply,
            })
            .map_err(|error| format!("could not queue output recovery: {error}"))?;
        Ok(response)
    }
}

fn recover(
    config: &AudioConfig,
    open: impl FnMut(&AudioConfig) -> Result<AudioOutputFormat, String>,
) -> Result<RecoveredOutput, String> {
    config
        .select_output(open)
        .map(|(format, selected, _)| RecoveredOutput {
            format,
            device: selected.output_device,
        })
}

#[cfg(test)]
#[path = "../tests/output/recovery.rs"]
pub(crate) mod tests;

#[cfg(all(test, target_os = "macos"))]
#[path = "../tests/output/phase_recovery.rs"]
#[cfg(feature = "test-support")]
pub mod phase_tests;

#[cfg(all(test, target_os = "macos"))]
#[path = "../tests/output/phase_recovery.rs"]
#[cfg(not(feature = "test-support"))]
mod phase_tests;
