use std::sync::mpsc::{SyncSender, sync_channel};
use std::thread::JoinHandle;

/// Owns a value that must stay on the thread that made it, such as a
/// `cpal::Stream`, on a thread of its own. Dropping the owner stops that
/// thread, which drops the value there.
pub(crate) struct ThreadOwner {
    stop: Option<SyncSender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl ThreadOwner {
    /// Run `initialize` on a new thread named `name` and keep its first
    /// result there; the second comes back to the caller.
    pub(crate) fn spawn<T: 'static, R: Send + 'static>(
        name: &str,
        initialize: impl FnOnce() -> Result<(T, R), String> + Send + 'static,
    ) -> Result<(Self, R), String> {
        let (ready_tx, ready_rx) = sync_channel(1);
        let (stop, stopped) = sync_channel(1);
        let thread = std::thread::Builder::new()
            .name(name.into())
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
            .map_err(|_| format!("{name} owner stopped during initialization"))??;
        Ok((owner, resources))
    }
}

impl Drop for ThreadOwner {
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
