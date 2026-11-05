use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};

use acacia_editor::host::{NavBakeRequest, nav_bake_message, nav_bake_report_value};
use acacia_editor::play::{NavBakeReport, bake_navmesh_in_new_child};
use acacia_editor::session::{
    EditorCommandErrorKind, EditorJobId, EditorJobKind, EditorJobOperation, EditorJobRequest,
    EditorSession,
};

pub(crate) type NavmeshBaker =
    Arc<dyn Fn(NavBakeRequest) -> Result<NavBakeReport, String> + Send + Sync>;

struct Active {
    id: EditorJobId,
    receiver: Receiver<Result<NavBakeReport, String>>,
}

/// Navmesh bakes, one at a time, each on a thread that waits on a play child of
/// its own. The rest keep their jobs queued.
pub(crate) struct NavigationBakes {
    baker: NavmeshBaker,
    waiting: VecDeque<(EditorJobId, NavBakeRequest)>,
    active: Option<Active>,
}

impl Default for NavigationBakes {
    fn default() -> Self {
        Self::with_baker(Arc::new(|bake| {
            bake_navmesh_in_new_child(&bake.vertices, &bake.indices, &bake.params)
                .map_err(|error| format!("Navmesh bake failed: {error}"))
        }))
    }
}

impl NavigationBakes {
    pub(crate) fn with_baker(baker: NavmeshBaker) -> Self {
        Self {
            baker,
            waiting: VecDeque::new(),
            active: None,
        }
    }

    pub(crate) fn request(
        &mut self,
        session: &mut EditorSession,
        bake: NavBakeRequest,
    ) -> EditorJobId {
        let id = session.enqueue_job_request(
            EditorJobRequest::new(
                EditorJobKind::Custom("NavigationBake".into()),
                "Bake Navmesh",
            )
            .with_operation(EditorJobOperation::Background),
        );
        self.waiting.push_back((id, bake));
        id
    }

    /// A bake changes nothing but its answer, so dropping the answer cancels it.
    /// Its thread and child end with the bake.
    pub(crate) fn cancel(&mut self, session: &mut EditorSession, id: EditorJobId) -> bool {
        if self.active.as_ref().is_some_and(|active| active.id == id) {
            self.active = None;
        } else if let Some(index) = self.waiting.iter().position(|(job, _)| *job == id) {
            self.waiting.remove(index);
        } else {
            return false;
        }
        session.cancel_job(id);
        true
    }

    /// Finish the bake that ended and start the next. Answers whether a job moved.
    pub(crate) fn tick(&mut self, session: &mut EditorSession) -> bool {
        let mut moved = false;
        let finished = self.active.as_ref().and_then(|active| {
            let outcome = match active.receiver.try_recv() {
                Ok(outcome) => outcome,
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => Err("The navmesh bake's worker stopped.".into()),
            };
            Some((active.id, outcome))
        });
        if let Some((id, outcome)) = finished {
            self.active = None;
            moved = true;
            match outcome {
                Ok(report) => {
                    let result = serde_json::to_value(nav_bake_report_value(&report))
                        .unwrap_or(serde_json::Value::Null);
                    session.complete_job_with_result(id, nav_bake_message(&report), result);
                }
                Err(message) => {
                    session.fail_job(id, EditorCommandErrorKind::State, message);
                }
            }
        }
        if self.active.is_none()
            && let Some((id, bake)) = self.waiting.pop_front()
        {
            session.start_job(id);
            let (sender, receiver) = mpsc::channel();
            let baker = Arc::clone(&self.baker);
            std::thread::spawn(move || {
                let _ = sender.send(baker(bake));
            });
            self.active = Some(Active { id, receiver });
            moved = true;
        }
        moved
    }
}
