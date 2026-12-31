use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};

use acacia_import_protocol::{CoordinatorFrame, CoordinatorFrameReader, FrameError, ImporterInvocation};

pub(super) enum CoordinatorInputEvent {
    Invoke {
        invocation: Box<ImporterInvocation>,
        cancellation: Arc<AtomicBool>,
    },
    Initialize,
    Shutdown,
    ProtocolViolation(String),
    ReadFailed(FrameError),
}

pub(super) struct CoordinatorInput {
    events: mpsc::Receiver<CoordinatorInputEvent>,
    state: Arc<InvocationState>,
}

impl CoordinatorInput {
    pub(super) fn start(
        reader: CoordinatorFrameReader<impl Read + Send + 'static>,
        on_cancel: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Result<Self, std::io::Error> {
        let state = Arc::new(InvocationState::default());
        let reader_state = Arc::clone(&state);
        let (sender, events) = mpsc::channel();
        // A dedicated reader can block in the pipe for the worker's lifetime
        // while the invocation thread runs importer code. A timeout poll would
        // only add cancellation latency and a sleeping loop around a blocking
        // operation.
        std::thread::Builder::new()
            .name("acacia-import-coordinator-input".to_string())
            .spawn(move || read_frames(reader, &reader_state, &sender, on_cancel.as_deref()))?;
        Ok(Self { events, state })
    }

    pub(super) fn recv(&self) -> Result<CoordinatorInputEvent, mpsc::RecvError> {
        self.events.recv()
    }

    pub(super) fn complete(&self, request_id: u64) -> Result<(), String> {
        self.state.complete(request_id)
    }
}

fn read_frames(
    mut reader: CoordinatorFrameReader<impl Read>,
    state: &InvocationState,
    sender: &mpsc::Sender<CoordinatorInputEvent>,
    on_cancel: Option<&(dyn Fn() + Send + Sync)>,
) {
    loop {
        let frame = match reader.read_frame() {
            Ok(frame) => frame,
            Err(error) => {
                let _ = sender.send(CoordinatorInputEvent::ReadFailed(error));
                return;
            }
        };
        match frame {
            CoordinatorFrame::Initialize(_) => {
                let _ = sender.send(CoordinatorInputEvent::Initialize);
                return;
            }
            CoordinatorFrame::Invoke(invocation) => {
                let cancellation = match state.begin(invocation.request_id()) {
                    Ok(cancellation) => cancellation,
                    Err(message) => {
                        let _ = sender.send(CoordinatorInputEvent::ProtocolViolation(message));
                        return;
                    }
                };
                if sender
                    .send(CoordinatorInputEvent::Invoke {
                        invocation,
                        cancellation,
                    })
                    .is_err()
                {
                    return;
                }
            }
            CoordinatorFrame::Cancel { request_id } => match state.cancel(request_id) {
                CancelResult::Accepted { notify_active } => {
                    if notify_active && let Some(on_cancel) = on_cancel {
                        on_cancel();
                    }
                }
                CancelResult::ActiveViolation => return,
                CancelResult::IdleViolation(message) => {
                    let _ = sender.send(CoordinatorInputEvent::ProtocolViolation(message));
                    return;
                }
            },
            CoordinatorFrame::Shutdown => {
                let _ = sender.send(CoordinatorInputEvent::Shutdown);
                return;
            }
        }
    }
}

#[derive(Default)]
struct InvocationState {
    inner: Mutex<InvocationStateInner>,
}

#[derive(Default)]
struct InvocationStateInner {
    active: Option<ActiveInvocation>,
    last_completed: Option<u64>,
}

struct ActiveInvocation {
    request_id: u64,
    cancellation: Arc<AtomicBool>,
    violation: Option<String>,
}

enum CancelResult {
    Accepted { notify_active: bool },
    ActiveViolation,
    IdleViolation(String),
}

impl InvocationState {
    fn begin(&self, request_id: u64) -> Result<Arc<AtomicBool>, String> {
        let mut state = self.lock();
        if let Some(active) = state.active.as_ref() {
            return Err(format!(
                "request {request_id} arrived while request {} was active",
                active.request_id
            ));
        }
        if let Some(last_completed) = state.last_completed
            && request_id <= last_completed
        {
            return Err(format!(
                "request id {request_id} is not greater than previous request id {last_completed}"
            ));
        }
        let cancellation = Arc::new(AtomicBool::new(false));
        state.active = Some(ActiveInvocation {
            request_id,
            cancellation: Arc::clone(&cancellation),
            violation: None,
        });
        Ok(cancellation)
    }

    fn cancel(&self, request_id: u64) -> CancelResult {
        let mut state = self.lock();
        if let Some(active) = state.active.as_mut() {
            if active.request_id == request_id {
                active.cancellation.store(true, Ordering::Release);
                return CancelResult::Accepted { notify_active: true };
            }
            let message = format!(
                "cancel named request {request_id} while request {} was active",
                active.request_id
            );
            active.cancellation.store(true, Ordering::Release);
            active.violation = Some(message);
            return CancelResult::ActiveViolation;
        }

        // A matching completed id is the unavoidable race between writing the
        // completion on stdout and receiving cancellation on stdin. Any other
        // idle id cannot name work the coordinator just observed as active.
        match state.last_completed {
            Some(last_completed) if last_completed == request_id => CancelResult::Accepted { notify_active: false },
            Some(last_completed) => CancelResult::IdleViolation(format!(
                "cancel named request {request_id} while request {last_completed} had completed and no request was active"
            )),
            None => {
                CancelResult::IdleViolation(format!("cancel named request {request_id} while no request was active"))
            }
        }
    }

    fn complete(&self, request_id: u64) -> Result<(), String> {
        let mut state = self.lock();
        let Some(active) = state.active.take() else {
            return Err(format!("request {request_id} completed while no request was active"));
        };
        if active.request_id != request_id {
            let active_request_id = active.request_id;
            state.active = Some(active);
            return Err(format!(
                "request {request_id} completed while request {active_request_id} was active"
            ));
        }
        state.last_completed = Some(request_id);
        match active.violation {
            Some(message) => Err(message),
            None => Ok(()),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, InvocationStateInner> {
        self.inner.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}
