use super::*;
use crate::render_coordinator::{RenderCoordinator, VIEWPORT_SETTLE_FRAME_REQUESTS};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BuildFollowUp {
    #[default]
    None,
    Play,
    Scripts,
    ScriptsThenPlay,
}

#[derive(Default)]
pub struct BuildUpdate {
    pub refresh_hints: Vec<EditorRefreshHint>,
    pub declarations: Option<acacia_api_manifest::DescriptorManifest>,
    pub warnings: Vec<String>,
    pub enter_play: bool,
    pub extension_reload: Option<EditorExtensionReload>,
    /// Player builds that ended, whose build postprocessors are still to run.
    pub player_builds: Vec<PlayerBuildReport>,
}

pub struct EditorExtensionReload {
    pub assembly: Option<PathBuf>,
}

impl BuildService {
    pub fn poll(&mut self, session: &mut EditorSession, render: &RenderCoordinator) -> BuildUpdate {
        let completions = self.poll_completions(session);
        let mut update = BuildUpdate {
            refresh_hints: completions.refresh_hints,
            player_builds: self.take_player_builds(),
            ..Default::default()
        };
        for event in completions.events {
            let follow_up = self.take_follow_up(event.job_id());
            let succeeded = match event {
                BuildEvent::ScriptsBuilt { job_id, outcome } => {
                    let assembly = outcome.script_assembly_path.clone();
                    let warning = outcome.descriptor_warning.clone();
                    let result =
                        crate::script_build::apply_script_build(session, outcome, |session| {
                            let result = crate::play_runtime::exit_play(
                                session,
                                || render.clear_timeline_scrub(),
                                |world| render.restore_play_world(world),
                            );
                            if result.is_ok() {
                                render.request_viewport(VIEWPORT_SETTLE_FRAME_REQUESTS);
                            }
                            result
                        });
                    update.extend_hints(&result.refresh_hints);
                    if result.is_success() {
                        session.complete_job(job_id, result.message);
                        update.extension_reload = Some(EditorExtensionReload {
                            assembly: Some(assembly),
                        });
                        update.warnings.extend(warning);
                        true
                    } else {
                        session.fail_job(
                            job_id,
                            result.error_kind.unwrap_or(EditorCommandErrorKind::State),
                            result.message,
                        );
                        false
                    }
                }
                BuildEvent::NativePluginsBuilt { .. } => {
                    update.extension_reload = Some(EditorExtensionReload { assembly: None });
                    let project = session.project_path().to_owned();
                    update.extend_hints(&crate::script_build::refresh_native_scripts(
                        session,
                        Path::new(&project),
                    ));
                    true
                }
                BuildEvent::Finished { .. } => false,
            };
            if succeeded {
                self.continue_build(session, follow_up, &mut update);
            }
        }
        update
    }

    fn continue_build(
        &mut self,
        session: &mut EditorSession,
        follow_up: BuildFollowUp,
        update: &mut BuildUpdate,
    ) {
        match follow_up {
            BuildFollowUp::None => {}
            BuildFollowUp::Play => update.enter_play = true,
            BuildFollowUp::Scripts | BuildFollowUp::ScriptsThenPlay => {
                let play = follow_up == BuildFollowUp::ScriptsThenPlay;
                let start = self.start_scripts(session, play);
                update.extend_hints(&start.result.refresh_hints);
                if !start.worker_started {
                    if start.result.is_success() {
                        // A project may disable scripts while its plugin build runs.
                        // A successful empty build still completes the requested chain.
                        update.enter_play |= play;
                    } else {
                        session.push_console_entry(ConsoleEntry::error(
                            format!("Plugins are built, but the follow-up script build did not start: {}", start.result.message),
                            "build",
                        ));
                        update.extend_hints(&[EditorRefreshHint::Console]);
                    }
                }
            }
        }
    }

    pub(super) fn take_follow_up(&mut self, job_id: EditorJobId) -> BuildFollowUp {
        if self.follow_up.is_some_and(|(id, _)| id == job_id) {
            self.follow_up.take().unwrap().1
        } else {
            BuildFollowUp::None
        }
    }
}

impl BuildUpdate {
    fn extend_hints(&mut self, hints: &[EditorRefreshHint]) {
        for hint in hints {
            if !self.refresh_hints.contains(hint) {
                self.refresh_hints.push(hint.clone());
            }
        }
    }

    pub fn complete_extensions(
        &mut self,
        services: &std::rc::Rc<crate::editor_services::EditorServices>,
    ) {
        let Some(reload) = self
            .extension_reload
            .take()
            .or_else(|| services.take_pending_extension_reload())
        else {
            return;
        };
        match services.reload_extensions(reload.assembly.as_deref()) {
            Ok(Some(manifest)) => {
                self.declarations = Some(manifest);
                self.extend_hints(&[EditorRefreshHint::Inspector]);
            }
            Ok(None) => {}
            Err(error) => {
                services
                    .session()
                    .borrow_mut()
                    .push_console_entry(ConsoleEntry::warn(
                        format!("Reloading editor plugins after script rebuild failed: {error}"),
                        "editor extensions",
                    ));
                self.extend_hints(&[EditorRefreshHint::Console]);
            }
        }
    }

    /// Run the build postprocessors of the player builds that ended. Call
    /// with no session borrow held: they run editor code.
    pub fn complete_player_builds(&mut self, services: &crate::editor_services::EditorServices) {
        for report in std::mem::take(&mut self.player_builds) {
            services.postprocess_player_build(report);
            self.extend_hints(&[EditorRefreshHint::Console]);
        }
    }
}

#[cfg(test)]
#[path = "../tests/builds/workflow.rs"]
mod tests;
