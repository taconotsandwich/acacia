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
#[path = "../tests/output/lifetime/mod.rs"]
mod tests;
