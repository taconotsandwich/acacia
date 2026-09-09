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
}
