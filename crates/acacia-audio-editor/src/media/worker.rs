//! The thread behind a media window. A device takes as long as it likes to open
//! and a render as long as it needs, so nothing of a rig runs on the frame tick.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

/// How often a rig holding something open is looked after.
const TICK: Duration = Duration::from_millis(20);
/// How often an idle rig is looked after.
const IDLE_TICK: Duration = Duration::from_millis(100);
/// How long dropping a worker waits for a device that will not close.
const STOP_WAIT: Duration = Duration::from_secs(2);

/// What lives on the thread: everything that holds an engine or a device.
pub(super) trait Rig {
    type Command: Send + 'static;
    type Status: Clone + Default + Send + 'static;

    fn handle(&mut self, command: Self::Command);
    /// Run the engine's frame, and let go of what has ended under it.
    fn tick(&mut self);
    fn status(&self) -> Self::Status;
    /// Whether it holds something open, which wants looking after more often.
    fn holds(&self) -> bool;
}

/// The running thread, from the window's side. Dropping it drops the rig there.
pub(super) struct Worker<R: Rig> {
    commands: Option<Sender<R::Command>>,
    status: Arc<Mutex<R::Status>>,
    stopped: Receiver<()>,
}

impl<R: Rig + 'static> Worker<R> {
    /// Run the rig `make` builds, on the thread, since an engine stays where it
    /// was made.
    pub(super) fn spawn(
        name: &str,
        make: impl FnOnce() -> R + Send + 'static,
    ) -> Result<Self, String> {
        let (commands, command_rx) = mpsc::channel();
        let (stopped_tx, stopped) = mpsc::channel::<()>();
        let status = Arc::new(Mutex::new(R::Status::default()));
        let shared = status.clone();
        thread::Builder::new()
            .name(name.to_owned())
            .spawn(move || {
                let _stopped = stopped_tx;
                run(make(), &command_rx, &shared);
            })
            .map_err(|error| format!("Could not start the {name} thread: {error}"))?;
        Ok(Self {
            commands: Some(commands),
            status,
            stopped,
        })
    }
}

impl<R: Rig> Worker<R> {
    pub(super) fn send(&self, command: R::Command) {
        if let Some(commands) = &self.commands {
            let _ = commands.send(command);
        }
    }

    pub(super) fn status(&self) -> R::Status {
        self.status
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn stop(&mut self) {
        drop(self.commands.take());
        let _ = self.stopped.recv_timeout(STOP_WAIT);
    }

    #[cfg(any(test, feature = "benchmarks"))]
    pub(super) fn close_checked(mut self) {
        self.stop();
        // A disconnected completion channel proves the rig was released. The
        // surrounding workload owns the hang watchdog; no speed verdict here.
        let _ = self.stopped.recv();
    }
}

impl<R: Rig> Drop for Worker<R> {
    fn drop(&mut self) {
        self.stop();
    }
}

fn run<R: Rig>(mut rig: R, commands: &Receiver<R::Command>, status: &Mutex<R::Status>) {
    loop {
        let wait = if rig.holds() { TICK } else { IDLE_TICK };
        match commands.recv_timeout(wait) {
            Ok(command) => rig.handle(command),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        rig.tick();
        *status.lock().unwrap_or_else(PoisonError::into_inner) = rig.status();
    }
}

#[cfg(any(test, feature = "benchmarks"))]
pub(super) fn run_checked<T: Send + 'static>(run: impl FnOnce() -> T + Send + 'static) -> T {
    let (completed, completion) = mpsc::channel();
    let worker = thread::spawn(move || {
        let result = run();
        let _ = completed.send(result);
    });
    let result = completion
        .recv_timeout(Duration::from_secs(30))
        .expect("media workload did not finish before its hang watchdog");
    worker.join().expect("media workload thread");
    result
}
