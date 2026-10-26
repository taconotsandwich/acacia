use crate::render_coordinator::RenderCoordinator;
use acacia_editor::session::{
    EditorCommandErrorKind, EditorJobId, EditorJobKind, EditorJobOperation, EditorJobRequest,
    EditorRefreshHint, EditorSession,
};
use acacia_light3d::ReflectionProbeData;
use acacia_lightbake::{BakeControl, BakeProgress, SceneBake};
use acacia_material::{ReflectionBakeError, ReflectionBakeEvent, ReflectionBakeTicket};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread::JoinHandle;
use uuid::Uuid;

mod input;
mod worker;
use input::Input;
use worker::{Failure, Publication};

pub use acacia_editor_protocol::routes::LightingBakeAction as LightingBakeRequest;

enum Work {
    Capture {
        tickets: Vec<(Uuid, ReflectionBakeTicket)>,
        complete: Vec<(Uuid, ReflectionProbeData)>,
        faces: Vec<u8>,
    },
    Trace {
        receiver: Receiver<Result<SceneBake, Failure>>,
        progress: Receiver<BakeProgress>,
        control: BakeControl,
        thread: JoinHandle<()>,
    },
    Publish {
        receiver: Receiver<Result<usize, String>>,
        thread: JoinHandle<()>,
    },
}

struct Active {
    id: EditorJobId,
    input: Input,
    work: Work,
}

#[derive(Default)]
pub(crate) struct LightingBakes {
    active: Option<Active>,
    retired: Vec<JoinHandle<()>>,
}

impl LightingBakes {
    pub fn start(
        &mut self,
        session: &mut EditorSession,
        render: &RenderCoordinator,
        request: LightingBakeRequest,
    ) -> Result<EditorJobId, String> {
        if self.active.is_some() {
            return Err("A lighting bake is already running.".into());
        }
        let input = Input::saved(session)?;
        let (label, work) = match request {
            LightingBakeRequest::Reflections => {
                render.reflect_authoring(session)?;
                let tickets = render.request_reflection_bakes()?;
                if tickets.is_empty() {
                    return Err("The world has no enabled reflection probes.".into());
                }
                let faces = vec![0; tickets.len()];
                (
                    "Bake Reflection Probes",
                    Work::Capture {
                        tickets,
                        complete: Vec::new(),
                        faces,
                    },
                )
            }
            LightingBakeRequest::Scene { profile } => {
                let profile = input.profile(profile.as_deref())?;
                let (sender, progress) = mpsc::channel();
                let control = BakeControl::with_progress(sender);
                let (thread, receiver) = worker::trace(input.clone(), profile, control.clone());
                (
                    "Bake Scene Lighting",
                    Work::Trace {
                        receiver,
                        progress,
                        control,
                        thread,
                    },
                )
            }
        };
        let id = session.enqueue_job_request(
            EditorJobRequest::new(EditorJobKind::Custom("LightingBake".into()), label)
                .with_operation(EditorJobOperation::Background),
        );
        session.start_job(id);
        self.active = Some(Active { id, input, work });
        if matches!(&self.active.as_ref().unwrap().work, Work::Capture { .. }) {
            render.request_reflection_bake_frame();
        }
        render.request_viewport(2);
        Ok(id)
    }

    pub fn cancel(
        &mut self,
        session: &mut EditorSession,
        id: EditorJobId,
        render: Option<&RenderCoordinator>,
    ) -> bool {
        let Some(active) = self.active.as_mut().filter(|active| active.id == id) else {
            return false;
        };
        match &active.work {
            Work::Publish { .. } => {
                session.push_console_entry(acacia_editor::state::ConsoleEntry::info(
                    "Lighting source files are being published; waiting for the terminal result.",
                    "lighting",
                ));
            }
            Work::Trace { control, .. } => {
                control.cancel();
                session.update_job_progress(id, 0, "Cancelling lighting bake...");
            }
            Work::Capture { tickets, .. } => {
                for (_, ticket) in tickets {
                    ticket.cancel();
                }
                session.cancel_job(id);
                self.active = None;
                if let Some(render) = render {
                    render.request_viewport(2);
                }
            }
        }
        true
    }

    pub fn tick(
        &mut self,
        session: &mut EditorSession,
        render: &RenderCoordinator,
    ) -> Vec<EditorRefreshHint> {
        self.retired.retain(|thread| !thread.is_finished());
        let Some(mut active) = self.active.take() else {
            return Vec::new();
        };
        if !active.input.current(session) && !matches!(&active.work, Work::Publish { .. }) {
            Self::retire(active.work, &mut self.retired);
            if active.input.same_project(session) {
                session.cancel_job(active.id);
            }
            render.request_viewport(2);
            return vec![EditorRefreshHint::Jobs];
        }
        let mut publication = None;
        let mut terminal = None;
        match &mut active.work {
            Work::Capture {
                tickets,
                complete,
                faces,
            } => {
                for (index, (node, ticket)) in tickets.iter().enumerate() {
                    loop {
                        match ticket.events.try_recv() {
                            Ok(ReflectionBakeEvent::FacesCompleted(count)) => faces[index] = count,
                            Ok(ReflectionBakeEvent::Finished(Ok(data))) => {
                                complete.push((*node, data));
                                break;
                            }
                            Ok(ReflectionBakeEvent::Finished(Err(error))) => {
                                terminal = Some(Err(match error {
                                    ReflectionBakeError::Cancelled => Failure::Cancelled,
                                    ReflectionBakeError::Failed(error) => Failure::Failed(error),
                                }));
                                break;
                            }
                            Err(TryRecvError::Empty) => break,
                            Err(TryRecvError::Disconnected) => {
                                if !complete.iter().any(|(completed, _)| completed == node) {
                                    terminal = Some(Err(Failure::Failed(
                                        "Reflection bake ended without a result.".into(),
                                    )));
                                }
                                break;
                            }
                        }
                    }
                }
                let completed: u64 = faces.iter().map(|&faces| u64::from(faces)).sum();
                let total = tickets.len() as u64 * 6;
                session.update_job_progress(active.id, ((completed * 95 / total).min(95)) as u8,
                    format!("Captured {completed}/{total} reflection faces; filtering and reading back completed probes."));
                if terminal.is_none() && complete.len() == tickets.len() {
                    publication = Some(Publication::Reflections(std::mem::take(complete)));
                }
                render.request_reflection_bake_frame();
            }
            Work::Trace {
                receiver,
                progress,
                control,
                ..
            } => {
                for value in progress.try_iter() {
                    let percent = value
                        .completed
                        .saturating_mul(95)
                        .checked_div(value.total)
                        .unwrap_or(0)
                        .min(95) as u8;
                    session.update_job_progress(
                        active.id,
                        percent,
                        format!("{}: {}/{}", value.phase, value.completed, value.total),
                    );
                }
                match receiver.try_recv() {
                    Ok(Ok(_)) if control.checkpoint().is_err() => {
                        terminal = Some(Err(Failure::Cancelled))
                    }
                    Ok(Ok(bake)) => {
                        for warning in &bake.warnings {
                            session.push_console_entry(acacia_editor::state::ConsoleEntry::info(
                                warning, "lighting",
                            ));
                        }
                        publication = Some(Publication::Scene(bake));
                    }
                    Ok(Err(error)) => terminal = Some(Err(error)),
                    Err(TryRecvError::Disconnected) => {
                        terminal = Some(Err(Failure::Failed(
                            "Lighting worker ended without a result.".into(),
                        )))
                    }
                    Err(TryRecvError::Empty) => {}
                }
            }
            Work::Publish { receiver, .. } => match receiver.try_recv() {
                Ok(result) => terminal = Some(result.map_err(Failure::Failed)),
                Err(TryRecvError::Disconnected) => {
                    terminal = Some(Err(Failure::Failed(
                        "Lighting publication ended without a result.".into(),
                    )))
                }
                Err(TryRecvError::Empty) => {}
            },
        }
        if let Some(publication) = publication {
            if !active.input.current(session) || !active.input.source_unchanged() {
                Self::retire(active.work, &mut self.retired);
                session.cancel_job(active.id);
                return vec![EditorRefreshHint::Jobs];
            }
            let (thread, receiver) = worker::publish(active.input.clone(), publication);
            Self::retire(active.work, &mut self.retired);
            active.work = Work::Publish { receiver, thread };
            session.update_job_progress(active.id, 95, "Publishing baked lighting sources...");
        }
        if let Some(result) = terminal {
            Self::retire(active.work, &mut self.retired);
            let own_job = session.jobs().iter().any(|job| {
                job.id == active.id && job.kind == EditorJobKind::Custom("LightingBake".into())
            });
            if active.input.same_project(session) && own_job {
                match result {
                    Ok(count) => {
                        session.complete_job(active.id, format!("Published {count} baked lighting sources; asset import will refresh them."));
                    }
                    Err(Failure::Cancelled) => {
                        session.cancel_job(active.id);
                    }
                    Err(Failure::Failed(error)) => {
                        session.fail_job(active.id, EditorCommandErrorKind::Unknown, error);
                    }
                }
            }
            return vec![
                EditorRefreshHint::Jobs,
                EditorRefreshHint::Console,
                EditorRefreshHint::Assets,
            ];
        }
        self.active = Some(active);
        vec![EditorRefreshHint::Jobs]
    }

    fn retire(work: Work, retired: &mut Vec<JoinHandle<()>>) {
        match work {
            Work::Capture { tickets, .. } => {
                for (_, ticket) in tickets {
                    ticket.cancel();
                }
            }
            Work::Trace {
                control, thread, ..
            } => {
                control.cancel();
                retired.push(thread);
            }
            Work::Publish { thread, .. } => retired.push(thread),
        }
    }

    pub fn shutdown(&mut self) {
        if let Some(active) = self.active.take() {
            Self::retire(active.work, &mut self.retired);
        }
        for thread in self.retired.drain(..) {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
#[path = "tests/lighting_bakes/mod.rs"]
mod tests;
