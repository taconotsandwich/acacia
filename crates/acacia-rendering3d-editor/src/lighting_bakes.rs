//! The lighting bakes the editor runs in the background: scene lighting
//! traced on a worker and reflection probes captured by the Viewport's
//! renderer, published as the saved world's baked lighting sources.

use acacia_editor::session::{EditorCommandErrorKind, EditorJobId, EditorJobKind, EditorRefreshHint, EditorSession};
use acacia_editor_host::lighting_bakes::{LightingBakeJobs, LightingBakeProvider};
use acacia_editor_host::render_coordinator::RenderCoordinator;
use acacia_editor_protocol::routes::LightingBakeAction;
use acacia_light3d::{LightingBakeProfile, ReflectionProbeData};
use acacia_lightbake::{BakeControl, BakeProgress, SceneBake};
use acacia_material::{ReflectionBakeError, ReflectionBakeEvent, ReflectionBakeTicket};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread::JoinHandle;
use uuid::Uuid;

mod input;
pub(crate) mod schema;
mod worker;
use input::Input;
use worker::{Failure, Publication, Published};

use crate::lighting::{self, LightingGuideView};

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
        receiver: Receiver<Result<Published, String>>,
        thread: JoinHandle<()>,
    },
}

struct Active {
    id: EditorJobId,
    input: Input,
    work: Work,
}

#[derive(Default)]
struct LightingBakes {
    active: Option<Active>,
    retired: Vec<JoinHandle<()>>,
}

impl LightingBakeJobs for LightingBakes {
    fn start(
        &mut self,
        session: &mut EditorSession,
        render: &RenderCoordinator,
        request: LightingBakeAction,
    ) -> Result<EditorJobId, acacia_editor_host::lighting_bakes::LightingBakeError> {
        use acacia_editor_host::lighting_bakes::LightingBakeError;
        if self.active.is_some() {
            return Err(LightingBakeError::AlreadyRunning);
        }
        let input = Input::saved(session).map_err(LightingBakeError::input)?;
        let (label, work) = match request {
            LightingBakeAction::Reflections => {
                render.reflect_authoring(session)?;
                let tickets = render
                    .with_viewport(|view| lighting::request_reflection_bakes(view))
                    .ok_or(LightingBakeError::Render(
                        acacia_editor_host::render_coordinator::RenderCoordinatorError::Unavailable,
                    ))??;
                if tickets.is_empty() {
                    return Err(LightingBakeError::NoReflectionProbes);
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
            LightingBakeAction::Scene { profile } => {
                let profile = input.profile(profile.as_deref()).map_err(LightingBakeError::input)?;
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
        let id = session.enqueue_job(EditorJobKind::Custom("LightingBake".into()), label);
        session.start_job(id);
        self.active = Some(Active { id, input, work });
        if matches!(&self.active.as_ref().unwrap().work, Work::Capture { .. }) {
            render.request_background_capture();
        }
        render.request_viewport(2);
        Ok(id)
    }

    fn cancel(&mut self, session: &mut EditorSession, id: EditorJobId) -> bool {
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
            }
        }
        true
    }

    fn tick(&mut self, session: &mut EditorSession, render: &RenderCoordinator) -> Vec<EditorRefreshHint> {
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
                                    ReflectionBakeError::Bake(error) => Failure::Failed(error),
                                }));
                                break;
                            }
                            Err(TryRecvError::Empty) => break,
                            Err(TryRecvError::Disconnected) => {
                                if !complete.iter().any(|(completed, _)| completed == node) {
                                    terminal =
                                        Some(Err(Failure::Failed("Reflection bake ended without a result.".into())));
                                }
                                break;
                            }
                        }
                    }
                }
                let completed: u64 = faces.iter().map(|&faces| u64::from(faces)).sum();
                let total = tickets.len() as u64 * 6;
                session.update_job_progress(
                    active.id,
                    ((completed * 95 / total).min(95)) as u8,
                    format!(
                        "Captured {completed}/{total} reflection faces; filtering and reading back completed probes."
                    ),
                );
                if terminal.is_none() && complete.len() == tickets.len() {
                    publication = Some(Publication::Reflections(std::mem::take(complete)));
                }
                render.request_background_capture();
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
                    Ok(Ok(_)) if control.checkpoint().is_err() => terminal = Some(Err(Failure::Cancelled)),
                    Ok(Ok(bake)) => {
                        for warning in &bake.warnings {
                            session.push_console_entry(acacia_editor::state::ConsoleEntry::info(warning, "lighting"));
                        }
                        publication = Some(Publication::Scene(bake));
                    }
                    Ok(Err(error)) => terminal = Some(Err(error)),
                    Err(TryRecvError::Disconnected) => {
                        terminal = Some(Err(Failure::Failed("Lighting worker ended without a result.".into())))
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
            let own_job = session
                .jobs()
                .iter()
                .any(|job| job.id == active.id && job.kind == EditorJobKind::Custom("LightingBake".into()));
            if active.input.same_project(session) && own_job {
                match result {
                    Ok(Published::Scene(report)) => {
                        session.complete_job_with_result(active.id, report.message.clone(), report.into());
                    }
                    Ok(Published::Reflections(message)) => {
                        session.complete_job(active.id, message);
                    }
                    Err(Failure::Cancelled) => {
                        session.cancel_job(active.id);
                    }
                    Err(Failure::Failed(error)) => {
                        session.fail_job(active.id, EditorCommandErrorKind::Unknown, error);
                    }
                    Err(Failure::Undecodable(failed)) => {
                        let message = failed.message.clone();
                        session.editor_state().report_failed_load(failed);
                        session.fail_job(active.id, EditorCommandErrorKind::Unknown, message);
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

    fn scan_profile(&mut self, session: &mut EditorSession, render: &RenderCoordinator) -> Vec<EditorRefreshHint> {
        let profile = match session.presentation().lighting_profile.as_deref() {
            None => Ok(LightingBakeProfile::default()),
            Some(path) => std::fs::read_to_string(std::path::Path::new(session.project_path()).join(path))
                .map_err(|error| error.to_string())
                .and_then(|source| {
                    acacia_lightbake::parse_lighting_bake_profile(&source).map_err(|error| error.to_string())
                }),
        };
        let status = match profile {
            Ok(profile) => {
                show_guides(render, profile, session.presentation().show_texel_density);
                let node = session.inspector_target_id();
                render
                    .with_viewport_ref(|view| lighting::lighting_status(view, &profile, &node))
                    .unwrap_or_default()
            }
            Err(error) => {
                show_guides(render, LightingBakeProfile::default(), false);
                format!("Bake profile: {error}")
            }
        };
        if session.presentation().lighting_status == status {
            return Vec::new();
        }
        session.presentation_mut().lighting_status = status;
        vec![EditorRefreshHint::Inspector]
    }

    fn shutdown(&mut self) {
        if let Some(active) = self.active.take() {
            Self::retire(active.work, &mut self.retired);
        }
        for thread in self.retired.drain(..) {
            let _ = thread.join();
        }
    }
}

impl LightingBakes {
    fn retire(work: Work, retired: &mut Vec<JoinHandle<()>>) {
        match work {
            Work::Capture { tickets, .. } => {
                for (_, ticket) in tickets {
                    ticket.cancel();
                }
            }
            Work::Trace { control, thread, .. } => {
                control.cancel();
                retired.push(thread);
            }
            Work::Publish { thread, .. } => retired.push(thread),
        }
    }
}

/// Let the Viewport draw the lighting guides of `profile`, with the texel
/// density when `density` says so, and draw again if that changed them. A view
/// that draws them already is only read, so it stays known to show its world.
fn show_guides(render: &RenderCoordinator, profile: LightingBakeProfile, density: bool) {
    let guides = LightingGuideView { profile, density };
    let changes = render.with_viewport_ref(|view| lighting::changes_lighting_guides(view, &guides));
    if changes == Some(true) {
        render.with_viewport(|view| lighting::set_lighting_guides(view, guides));
        render.request_viewport(2);
    }
}

fn create() -> Box<dyn LightingBakeJobs> {
    Box::<LightingBakes>::default()
}

const LIGHTING: LightingBakeProvider = LightingBakeProvider {
    package: "acacia-rendering3d",
    create,
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(LIGHTING);
}

#[cfg(test)]
#[path = "tests/lighting_bakes/mod.rs"]
mod tests;
