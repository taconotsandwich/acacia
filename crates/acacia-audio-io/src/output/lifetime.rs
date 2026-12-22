use std::fmt;
use std::panic::{RefUnwindSafe, UnwindSafe};
use std::sync::mpsc::sync_channel;
use std::thread::JoinHandle;

/// Failure when spawning a [`ThreadOwner`] or initializing its thread-bound state.
#[derive(Debug)]
pub enum ThreadOwnerError {
    SpawnThread { name: String, source: std::io::Error },
    StoppedDuringInit { name: String },
    Initialize(Box<dyn std::error::Error + Send + Sync>),
}

impl fmt::Display for ThreadOwnerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SpawnThread { source, .. } => write!(f, "{source}"),
            Self::StoppedDuringInit { name } => write!(f, "{name} owner stopped during initialization"),
            Self::Initialize(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for ThreadOwnerError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::SpawnThread { source, .. } => Some(source),
            Self::StoppedDuringInit { .. } => None,
            Self::Initialize(error) => Some(error.as_ref()),
        }
    }
}

/// Owns a value that must stay on the thread that made it, such as a
/// `cpal::Stream`, on a thread of its own. Dropping the owner stops that
/// thread, which drops the value there.
pub struct ThreadOwner {
    stop: Option<crossbeam_channel::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

// `JoinHandle` is neither because its result sits in an `UnsafeCell`. Only
// `Drop` touches the handle here, through `&mut self`, so a panic never
// leaves a shared reference to a half-changed one.
impl UnwindSafe for ThreadOwner {}
impl RefUnwindSafe for ThreadOwner {}

impl ThreadOwner {
    /// Run `initialize` on a new thread named `name` and keep its first
    /// result there; the second comes back to the caller.
    #[cfg(test)]
    pub(crate) fn spawn<T: 'static, R: Send + 'static>(
        name: &str,
        initialize: impl FnOnce() -> Result<(T, R), super::OutputError> + Send + 'static,
    ) -> Result<(Self, R), ThreadOwnerError> {
        Self::spawn_service(name, initialize, |_: &mut T, (): ()| {})
            .map(|(owner, resources, _requests)| (owner, resources))
    }

    #[cfg(test)]
    pub(crate) fn spawn_service<T: 'static, R: Send + 'static, Q: Send + 'static>(
        name: &str,
        initialize: impl FnOnce() -> Result<(T, R), super::OutputError> + Send + 'static,
        handle: impl FnMut(&mut T, Q) + Send + 'static,
    ) -> Result<(Self, R, crossbeam_channel::Sender<Q>), ThreadOwnerError> {
        Self::spawn_event_service(
            name,
            move || {
                let (value, resources) = initialize()?;
                Ok((value, resources, crossbeam_channel::never::<()>()))
            },
            handle,
            |_, _: Option<()>| None,
        )
    }

    pub fn spawn_event_service<T: 'static, R: Send + 'static, Q: Send + 'static, E: Send + 'static>(
        name: &str,
        initialize: impl FnOnce()
            -> Result<(T, R, crossbeam_channel::Receiver<E>), Box<dyn std::error::Error + Send + Sync>>
        + Send
        + 'static,
        mut handle: impl FnMut(&mut T, Q) + Send + 'static,
        mut event: impl FnMut(&mut T, Option<E>) -> Option<std::time::Instant> + Send + 'static,
    ) -> Result<(Self, R, crossbeam_channel::Sender<Q>), ThreadOwnerError> {
        let (ready_tx, ready_rx) = sync_channel(1);
        let (stop, stopped) = crossbeam_channel::bounded(1);
        let (requests, mut incoming) = crossbeam_channel::bounded(8);
        let thread = std::thread::Builder::new()
            .name(name.into())
            .spawn(move || match initialize() {
                Ok((mut output, resources, mut events)) => {
                    let mut deadline = event(&mut output, None);
                    if ready_tx.send(Ok(resources)).is_ok() {
                        loop {
                            let timer = deadline.map_or_else(crossbeam_channel::never, crossbeam_channel::at);
                            crossbeam_channel::select! {
                                recv(stopped) -> _ => break,
                                recv(incoming) -> request => match request {
                                    Ok(request) => handle(&mut output, request),
                                    Err(_) => incoming = crossbeam_channel::never(),
                                },
                                recv(events) -> notification => match notification {
                                    Ok(notification) => deadline = event(&mut output, Some(notification)),
                                    Err(_) => events = crossbeam_channel::never(),
                                },
                                recv(timer) -> _ => deadline = event(&mut output, None),
                            }
                        }
                    }
                    drop(output);
                }
                Err(error) => {
                    let _ = ready_tx.send(Err(error));
                }
            })
            .map_err(|source| ThreadOwnerError::SpawnThread {
                name: name.to_owned(),
                source,
            })?;
        let owner = Self {
            stop: Some(stop),
            thread: Some(thread),
        };
        let resources = ready_rx
            .recv()
            .map_err(|_| ThreadOwnerError::StoppedDuringInit { name: name.to_owned() })?
            .map_err(ThreadOwnerError::Initialize)?;
        Ok((owner, resources, requests))
    }
}

impl Drop for ThreadOwner {
    fn drop(&mut self) {
        self.stop.take();
        if let Some(thread) = self.thread.take() {
            // A weak callback can release the last owner on its own thread.
            // Disconnecting stop still drops the resource there after it returns.
            if thread.thread().id() != std::thread::current().id() {
                let _ = thread.join();
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/output/lifetime/mod.rs"]
pub(crate) mod tests;
