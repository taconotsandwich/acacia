//! The editors this session started on other projects, each followed by a job
//! until it is ready.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};

use acacia_editor::host::job_error_kind;
use acacia_editor::launcher::{EditorStart, StartedEditor};
use acacia_editor::session::{EditorCommandErrorKind, EditorJobId, EditorJobKind, EditorSession};
use acacia_editor_protocol::EditorHostError;

enum Update {
    Step { percent: u8, step: String },
    Ended(Result<StartedEditor, EditorHostError>),
}

struct Following {
    id: EditorJobId,
    /// Set to stop the editor.
    stop: Arc<AtomicBool>,
    updates: Receiver<Update>,
}

/// Each start is followed on a thread of its own, which ends with it.
#[derive(Default)]
pub(crate) struct EditorStarts {
    following: Vec<Following>,
}

impl EditorStarts {
    /// Follow `start` in a new job.
    pub(crate) fn follow(&mut self, session: &mut EditorSession, start: Box<dyn EditorStart>) -> EditorJobId {
        let id = session.enqueue_job(EditorJobKind::Custom("EditorStart".into()), "Start Editor");
        session.start_job(id);
        let stop = Arc::new(AtomicBool::new(false));
        let (sender, updates) = mpsc::channel();
        let stopping = Arc::clone(&stop);
        std::thread::spawn(move || {
            let report = |fraction: f32, step: &str| {
                let _ = sender.send(Update::Step {
                    percent: (fraction * 100.0) as u8,
                    step: step.to_owned(),
                });
            };
            let ended = start.follow(&stopping, &report);
            let _ = sender.send(Update::Ended(ended));
        });
        self.following.push(Following { id, stop, updates });
        id
    }

    /// Stop the editor the job `id` follows. The job ends once that has exited.
    /// Answers whether `id` is such a job.
    pub(crate) fn cancel(&self, id: EditorJobId) -> bool {
        let start = self.following.iter().find(|start| start.id == id);
        if let Some(start) = start {
            start.stop.store(true, Ordering::Relaxed);
        }
        start.is_some()
    }

    /// Bring every job up to date, and answer whether one moved.
    pub(crate) fn tick(&mut self, session: &mut EditorSession) -> bool {
        let mut moved = false;
        self.following.retain(|start| {
            loop {
                let ended = match start.updates.try_recv() {
                    Ok(Update::Step { percent, step }) => {
                        session.update_job_progress(start.id, percent, step);
                        moved = true;
                        continue;
                    }
                    Ok(Update::Ended(ended)) => ended.map_err(|error| (job_error_kind(&error.kind), error.message)),
                    Err(TryRecvError::Empty) => return true,
                    Err(TryRecvError::Disconnected) => Err((
                        EditorCommandErrorKind::Unknown,
                        "The start of the editor is not followed any more.".into(),
                    )),
                };
                moved = true;
                match ended {
                    Ok(started) => {
                        let result = serde_json::to_value(started.result).unwrap_or(serde_json::Value::Null);
                        session.complete_job_with_result(start.id, started.message, result);
                    }
                    Err(_) if start.stop.load(Ordering::Relaxed) => {
                        session.cancel_job(start.id);
                    }
                    Err((kind, message)) => {
                        session.fail_job(start.id, kind, message);
                    }
                }
                return false;
            }
        });
        moved
    }
}

#[cfg(test)]
#[path = "tests/editor_starts.rs"]
mod tests;
