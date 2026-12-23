//! `RuntimePlayBackend` driven from its own thread, for the suites that hand
//! an `EditorSession` an in-process play backend.

use acacia_editor::play::{PlayError, PlayModeBackend, PlaySessionStart, PlayStepResult, PlayViewport};
use acacia_editor_runtime::RuntimePlayBackend;
use acacia_inspection::{InspectionReply, InspectionRequest, PlaySessionId};
use acacia_node::NodeFile;

type BackendJob = Box<dyn FnOnce(&mut RuntimePlayBackend) + Send>;

struct WorkerState {
    tx: Option<std::sync::mpsc::Sender<BackendJob>>,
    handle: Option<std::thread::JoinHandle<()>>,
}

pub(super) struct SendRuntimePlayBackend {
    // Keep RuntimePlayBackend on a dedicated worker thread so the test backend
    // stays Send even when feature unification enables `acacia-editor-runtime/project-tests`.
    state: std::sync::Mutex<WorkerState>,
}

impl std::fmt::Debug for SendRuntimePlayBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SendRuntimePlayBackend").finish_non_exhaustive()
    }
}

impl Drop for SendRuntimePlayBackend {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.state.lock() {
            drop(guard.tx.take());
            if let Some(handle) = guard.handle.take() {
                let _ = handle.join();
            }
        }
    }
}

impl SendRuntimePlayBackend {
    /// Build the backend on its worker thread, where it stays.
    pub(super) fn new(build: impl FnOnce() -> RuntimePlayBackend + Send + 'static) -> Self {
        let (tx, rx) = std::sync::mpsc::channel::<BackendJob>();
        let handle = std::thread::spawn(move || {
            let mut inner = build();
            while let Ok(job) = rx.recv() {
                job(&mut inner);
            }
        });
        Self {
            state: std::sync::Mutex::new(WorkerState {
                tx: Some(tx),
                handle: Some(handle),
            }),
        }
    }

    fn call<R: Send + 'static>(&self, op: impl FnOnce(&mut RuntimePlayBackend) -> R + Send + 'static) -> R {
        let (reply_tx, reply_rx) = std::sync::mpsc::sync_channel(1);
        let guard = self.state.lock().expect("runtime play backend lock poisoned");
        let tx = guard.tx.as_ref().expect("runtime play backend already dropped");
        tx.send(Box::new(move |inner| {
            let _ = reply_tx.send(op(inner));
        }))
        .expect("runtime play backend worker stopped");
        drop(guard);
        reply_rx.recv().expect("runtime play backend reply dropped")
    }
}

impl PlayModeBackend for SendRuntimePlayBackend {
    fn set_viewport(&mut self, viewport: PlayViewport) -> Result<(), PlayError> {
        self.call(move |inner| inner.set_viewport(viewport))
    }

    fn enter(&mut self, start: PlaySessionStart<'_>) -> Result<PlayStepResult, PlayError> {
        let PlaySessionStart {
            world, project_root, ..
        } = start;
        let world = world.clone();
        let project_root = project_root.to_path_buf();
        self.call(move |inner| inner.enter(PlaySessionStart::new(&world, &project_root)))
    }

    fn step(&mut self, frames: u32) -> Result<PlayStepResult, PlayError> {
        self.call(move |inner| inner.step(frames))
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        self.call(|inner| inner.exit())
    }

    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        self.call(|inner| inner.snapshot())
    }

    fn inspection_session(&self) -> Option<PlaySessionId> {
        self.call(|inner| inner.inspection_session())
    }

    fn inspect(&mut self, request: InspectionRequest) -> InspectionReply {
        self.call(move |inner| inner.inspect(request))
    }

    fn inspection_command(&mut self, request: InspectionRequest) -> InspectionReply {
        self.call(move |inner| inner.inspection_command(request))
    }

    fn is_active(&self) -> bool {
        self.call(|inner| inner.is_active())
    }

    fn scripts_loaded(&self) -> bool {
        self.call(|inner| inner.scripts_loaded())
    }
}
