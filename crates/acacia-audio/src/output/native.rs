use super::*;

struct SwitchRequest {
    config: AudioConfig,
    reply: std::sync::mpsc::SyncSender<Result<AudioOutputFormat, String>>,
}

pub(crate) struct OutputLifetime {
    _owner: ThreadOwner,
    requests: crossbeam_channel::Sender<SwitchRequest>,
}

impl OutputLifetime {
    pub(super) fn open(
        config: AudioConfig,
        diagnostics: AudioDiagnostics,
        control: AudioRuntimeControl,
        clock: Option<Arc<DspClock>>,
    ) -> Result<(Self, OutputResources), String> {
        let (owner, resources, requests) = ThreadOwner::spawn_service(
            "acacia-audio-output",
            move || AudioOutputStream::open(&config, diagnostics, control, clock),
            |output: &mut AudioOutputStream, request: SwitchRequest| {
                let _ = request.reply.send(output.switch_device(&request.config));
            },
        )?;
        Ok((
            Self {
                _owner: owner,
                requests,
            },
            resources,
        ))
    }

    pub(crate) fn switch_device(&self, config: &AudioConfig) -> Result<AudioOutputFormat, String> {
        let (reply, response) = std::sync::mpsc::sync_channel(1);
        self.requests
            .send(SwitchRequest {
                config: config.clone(),
                reply,
            })
            .map_err(|_| "audio output owner stopped".to_owned())?;
        response
            .recv()
            .map_err(|_| "audio output owner stopped during device switch".to_owned())?
    }
}
