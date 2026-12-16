#[cfg(not(target_arch = "wasm32"))]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::{Arc, Condvar, Mutex, OnceLock, mpsc};

#[cfg(not(target_arch = "wasm32"))]
use acacia_core::SaveTaskHandle;
use acacia_core::{PersistenceError, SaveTask};

#[cfg(not(target_arch = "wasm32"))]
type Job = Box<dyn FnOnce() + Send>;

#[cfg(not(target_arch = "wasm32"))]
fn worker_sender() -> &'static Mutex<mpsc::Sender<Job>> {
    static WORKER: OnceLock<Mutex<mpsc::Sender<Job>>> = OnceLock::new();
    WORKER.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Job>();
        let _ = std::thread::Builder::new()
            .name("acacia-save-worker".to_owned())
            .spawn(move || {
                while let Ok(job) = rx.recv() {
                    job();
                }
            });
        Mutex::new(tx)
    })
}

#[cfg(not(target_arch = "wasm32"))]
struct WorkerTaskState<T> {
    result: Mutex<Option<Result<T, PersistenceError>>>,
    ready: Condvar,
    cancelled: AtomicBool,
}

#[cfg(not(target_arch = "wasm32"))]
struct WorkerTaskHandle<T> {
    state: Arc<WorkerTaskState<T>>,
}

#[cfg(not(target_arch = "wasm32"))]
impl<T: Send + 'static> SaveTaskHandle<T> for WorkerTaskHandle<T> {
    fn is_complete(&self) -> bool {
        self.state.result.lock().map(|slot| slot.is_some()).unwrap_or(true)
    }

    fn try_take(&mut self) -> Option<Result<T, PersistenceError>> {
        match self.state.result.lock() {
            Ok(mut slot) => slot.take(),
            Err(_) => Some(Err(PersistenceError::InvalidData(
                "save worker task lock poisoned".to_owned(),
            ))),
        }
    }

    fn wait(self: Box<Self>) -> Result<T, PersistenceError> {
        let mut guard = self
            .state
            .result
            .lock()
            .map_err(|_| PersistenceError::InvalidData("save worker task lock poisoned".to_owned()))?;
        while guard.is_none() {
            guard = self
                .state
                .ready
                .wait(guard)
                .map_err(|_| PersistenceError::InvalidData("save worker task lock poisoned".to_owned()))?;
        }
        guard
            .take()
            .unwrap_or_else(|| Err(PersistenceError::InvalidData("save task already taken".to_owned())))
    }

    fn cancel(self: Box<Self>) {
        self.state.cancelled.store(true, Ordering::Release);
    }
}

/// Dispatch an asynchronous save operation onto the shared worker thread.
pub(crate) fn spawn_save_task<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, PersistenceError> + Send + 'static,
) -> SaveTask<T> {
    #[cfg(target_arch = "wasm32")]
    {
        SaveTask::ready(work())
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let state = Arc::new(WorkerTaskState {
            result: Mutex::new(None),
            ready: Condvar::new(),
            cancelled: AtomicBool::new(false),
        });
        let worker_state = state.clone();
        let job: Job = Box::new(move || {
            if worker_state.cancelled.load(Ordering::Acquire) {
                return;
            }
            let outcome = work();
            if worker_state.cancelled.load(Ordering::Acquire) {
                return;
            }
            if let Ok(mut slot) = worker_state.result.lock() {
                *slot = Some(outcome);
            }
            worker_state.ready.notify_all();
        });
        let sent = worker_sender()
            .lock()
            .ok()
            .is_some_and(|sender| sender.send(job).is_ok());
        if !sent {
            return SaveTask::ready(Err(PersistenceError::IO(
                "save worker thread is unavailable".to_owned(),
            )));
        }
        SaveTask::from_handle(WorkerTaskHandle { state })
    }
}
