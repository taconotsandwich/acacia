use super::play_wait::report_play_build_cancelled;
use super::*;
use std::cell::RefCell;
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
    pub(crate) play_build_failed: bool,
    pub(crate) native_scripts_failed: bool,
    pub extension_reload: Option<EditorExtensionReload>,
    /// Player builds that ended, whose build postprocessors are still to run.
    pub player_builds: Vec<PlayerBuildReport>,
    pending_script: Option<PendingScriptBuild>,
    ready_follow_up: Option<BuildFollowUp>,
}

struct PendingScriptBuild {
    job_id: EditorJobId,
    outcome: BuildOutcome,
    follow_up: BuildFollowUp,
    native_changed: bool,
}

pub struct EditorExtensionReload {
    pub assembly: Option<PathBuf>,
}

impl BuildService {
    pub fn poll(&mut self, session: &mut EditorSession) -> BuildUpdate {
        let completions = self.poll_completions(session);
        let mut update = BuildUpdate {
            refresh_hints: completions.refresh_hints,
            native_scripts_failed: completions.native_scripts_failed,
            play_build_failed: std::mem::take(&mut self.play_build_failed),
            player_builds: self.take_player_builds(),
            ..Default::default()
        };
        for event in completions.events {
            let follow_up = self.take_follow_up(event.job_id());
            let succeeded = match event {
                BuildEvent::ScriptsBuilt {
                    job_id,
                    outcome,
                    native_changed,
                } => {
                    update.pending_script = Some(PendingScriptBuild {
                        job_id,
                        outcome,
                        follow_up,
                        native_changed,
                    });
                    false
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
                BuildEvent::Finished { job_id } => {
                    if follow_up.includes_play() {
                        update.play_build_failed = true;
                        if job_status(session, job_id) == Some(EditorJobStatus::Cancelled) {
                            report_play_build_cancelled(session, job_id);
                        }
                    }
                    false
                }
            };
            if succeeded {
                self.continue_build(session, follow_up, &mut update);
            }
        }
        update
    }

    /// Start a completed script build's follow-up after its callbacks ran.
    pub fn continue_pending_builds(
        &mut self,
        session: &mut EditorSession,
        update: &mut BuildUpdate,
    ) {
        if let Some(follow_up) = update.ready_follow_up.take() {
            self.continue_build(session, follow_up, update);
        }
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
                let start = self.start_scripts(session, play, false);
                update.extend_hints(&start.result.refresh_hints);
                if !start.worker_started {
                    if start.result.is_success() {
                        // A project may disable scripts while its plugin build runs.
                        // A successful empty build still completes the requested chain.
                        update.enter_play |= play;
                    } else {
                        update.play_build_failed |= play;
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
    /// A successful script outcome may stop Play and run editor code. Complete
    /// it with neither the session nor the build service borrowed, before the
    /// old editor code is reloaded.
    pub fn complete_script_builds(
        &mut self,
        session: &RefCell<EditorSession>,
        stop_play: impl FnOnce() -> Result<EditorCommandResult, String>,
    ) {
        let Some(pending) = self.pending_script.take() else {
            return;
        };
        let assembly = pending.outcome.script_assembly_path.clone();
        let warning = pending.outcome.descriptor_warning.clone();
        let result = crate::script_build::apply_script_build(
            session,
            pending.outcome,
            pending.native_changed,
            stop_play,
        );
        self.extend_hints(&result.refresh_hints);
        let mut session = session.borrow_mut();
        if result.is_success() {
            session.complete_job(pending.job_id, result.message);
            self.extension_reload = Some(EditorExtensionReload { assembly });
            self.warnings.extend(warning);
            self.ready_follow_up = Some(pending.follow_up);
        } else {
            self.play_build_failed |= pending.follow_up.includes_play();
            self.native_scripts_failed |= pending.native_changed;
            session.fail_job(
                pending.job_id,
                result.error_kind.unwrap_or(EditorCommandErrorKind::State),
                result.message,
            );
        }
    }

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
