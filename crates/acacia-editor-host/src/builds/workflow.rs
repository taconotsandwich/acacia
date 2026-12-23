use super::play_wait::report_play_build_cancelled;
use super::*;
use crate::play_builds::PendingPlayBuilds;
use acacia_editor::session::ScriptChangePolicy;
use std::cell::RefCell;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BuildFollowUp {
    #[default]
    None,
    Play,
    Scripts(BuildRoles),
    ScriptsThenPlay(BuildRoles),
    /// The plugins of the builds first, then their scripts, then Play.
    PluginsThenPlay(PendingPlayBuilds),
}

impl BuildFollowUp {
    /// Play, after the scripts of `roles` where there are any to build.
    pub(crate) fn scripts_then_play(roles: BuildRoles) -> Self {
        if roles.any() {
            Self::ScriptsThenPlay(roles)
        } else {
            Self::Play
        }
    }
}

#[derive(Default)]
pub struct BuildUpdate {
    pub refresh_hints: Vec<EditorRefreshHint>,
    pub declarations: Option<acacia_api_manifest::DescriptorManifest>,
    pub warnings: Vec<String>,
    pub enter_play: bool,
    pub(crate) play_build_failed: bool,
    pub(crate) native_scripts_failed: bool,
    /// A build of the client's scripts alone ended while Play runs a server
    /// with scripts, and the games reload after a build of both.
    pub(crate) server_scripts_due: bool,
    pub extension_reload: Option<EditorExtensionReload>,
    /// Player builds that ended, whose build postprocessors are still to run.
    pub player_builds: Vec<PlayerBuildReport>,
    pending_script: Option<PendingScriptBuild>,
    ready_follow_up: Option<BuildFollowUp>,
}

struct PendingScriptBuild {
    job_id: EditorJobId,
    built: BuiltScripts,
    failure: Option<Box<EditorProjectError>>,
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
        if completions.client_plugins_built {
            update.extension_reload = Some(EditorExtensionReload { assembly: None });
            let project = session.project_path().to_owned();
            update.extend_hints(&crate::script_build::refresh_native_scripts(
                session,
                Path::new(&project),
            ));
        }
        for event in completions.events {
            let follow_up = self.take_follow_up(event.job_id());
            let succeeded = match event {
                BuildEvent::ScriptsBuilt {
                    job_id,
                    built,
                    failure,
                    native_changed,
                } => {
                    update.pending_script = Some(PendingScriptBuild {
                        job_id,
                        built,
                        failure,
                        follow_up,
                        native_changed,
                    });
                    false
                }
                BuildEvent::NativePluginsBuilt { .. } | BuildEvent::RouteEnded { .. } => true,
                BuildEvent::Finished { job_id } => {
                    update.end_play_wait(session, job_id, follow_up);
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
    pub fn continue_pending_builds(&mut self, session: &mut EditorSession, update: &mut BuildUpdate) {
        if let Some(follow_up) = update.ready_follow_up.take() {
            self.continue_build(session, follow_up, update);
        }
    }

    fn continue_build(&mut self, session: &mut EditorSession, follow_up: BuildFollowUp, update: &mut BuildUpdate) {
        match follow_up {
            BuildFollowUp::None => {}
            BuildFollowUp::Play => update.enter_play = true,
            BuildFollowUp::PluginsThenPlay(pending) => {
                // The build before it gave the lease back, so this one starts.
                let next = BuildFollowUp::scripts_then_play(pending.scripts);
                let start = self.start_native_plugins(session, pending.native_plugins, next);
                update.extend_hints(&start.result.refresh_hints);
            }
            BuildFollowUp::Scripts(roles) | BuildFollowUp::ScriptsThenPlay(roles) => {
                let play = follow_up.includes_play();
                let start = self.start_scripts(session, roles, play, false);
                update.extend_hints(&start.result.refresh_hints);
                if !start.worker_started {
                    if start.result.is_success() {
                        // A project may disable scripts while its plugin build runs.
                        // A successful empty build still completes the requested chain.
                        update.enter_play |= play;
                    } else {
                        update.play_build_failed |= play;
                        session.push_console_entry(ConsoleEntry::error(
                            format!(
                                "The build is done, but the follow-up script build did not start: {}",
                                start.result.message
                            ),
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

/// Whether Play runs a server whose scripts a build of the client's alone left
/// out, as one does that began before the server. Scripts that load by a stop
/// of Play need none of it.
fn leaves_server_out(session: &EditorSession, native_changed: bool) -> bool {
    let left_out = BuildRoles::in_use(session).without(BuildRoles::CLIENT);
    session.script_change_policy() != ScriptChangePolicy::StopPlayAndReload
        && roles_with_scripts(session, left_out, native_changed).any()
}

impl BuildUpdate {
    /// A client's script outcome may stop Play and run editor code. Complete
    /// it with neither the session nor the build service borrowed, before the
    /// old editor code is reloaded. The outcome of a server's half is only
    /// reported, and one that failed ends the job without undoing the client's.
    pub fn complete_script_builds(
        &mut self,
        session: &RefCell<EditorSession>,
        stop_play: impl FnOnce() -> Result<EditorCommandResult, crate::play_runtime::ExitPlayError>,
    ) {
        let Some(PendingScriptBuild {
            job_id,
            built: BuiltScripts { client, server },
            failure,
            follow_up,
            native_changed,
        }) = self.pending_script.take()
        else {
            return;
        };
        let report = client
            .as_ref()
            .or(server.as_ref())
            .map(project::ScriptBuildReport::from);
        let server_due = failure.is_none() && server.is_none() && leaves_server_out(&session.borrow(), native_changed);
        let mut results = Vec::new();
        if let Some(outcome) = client {
            let assembly = outcome.script_assembly_path.clone();
            let warning = outcome
                .editor_metadata
                .as_ref()
                .and_then(|metadata| metadata.descriptor_warning.clone());
            let result =
                crate::script_build::apply_script_build(session, outcome, native_changed, server_due, stop_play);
            if result.is_success() {
                self.extension_reload = Some(EditorExtensionReload { assembly });
                self.warnings.extend(warning);
                self.server_scripts_due = server_due;
            }
            // The server's half builds the same edited Rust scripts.
            self.native_scripts_failed |= native_changed && (server_due || !result.is_success());
            results.push(result);
        }
        let mut session = session.borrow_mut();
        results.extend(server.map(|outcome| {
            let mut result = session.apply_script_build_result(Ok(outcome));
            if native_changed {
                result.message = "The server's scripts built.".into();
            }
            result
        }));
        let cancelled = matches!(failure.as_deref(), Some(EditorProjectError::BuildCancelled));
        if let Some(error) = failure.filter(|_| !cancelled) {
            results.push(session.apply_script_build_result(Err(*error)));
        }
        for result in &results {
            self.extend_hints(&result.refresh_hints);
        }
        if cancelled {
            session.cancel_job(job_id);
            self.end_play_wait(&mut session, job_id, follow_up);
        } else if let Some(failed) = results.iter().find(|result| !result.is_success()) {
            let kind = failed.error_kind.clone().unwrap_or(EditorCommandErrorKind::State);
            session.fail_job(job_id, kind, failed.message.clone());
            self.end_play_wait(&mut session, job_id, follow_up);
        } else {
            let messages: Vec<_> = results.into_iter().map(|result| result.message).collect();
            session.complete_job_with_result(job_id, messages.join(" "), json!(report));
            // Play that waits for this build needs no other when it runs by now,
            // and none holds back the build of the server's scripts.
            self.ready_follow_up = Some(if server_due && follow_up.includes_play() {
                BuildFollowUp::Play
            } else {
                follow_up
            });
        }
    }

    /// Tell a Play that waited for `job_id` that its build did not succeed.
    fn end_play_wait(&mut self, session: &mut EditorSession, job_id: EditorJobId, follow_up: BuildFollowUp) {
        if !follow_up.includes_play() {
            return;
        }
        self.play_build_failed = true;
        if job_status(session, job_id) == Some(EditorJobStatus::Cancelled) {
            report_play_build_cancelled(session, job_id);
        }
    }

    fn extend_hints(&mut self, hints: &[EditorRefreshHint]) {
        for hint in hints {
            if !self.refresh_hints.contains(hint) {
                self.refresh_hints.push(hint.clone());
            }
        }
    }

    pub fn complete_extensions(&mut self, services: &std::rc::Rc<crate::editor_services::EditorServices>) {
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
                services.session().borrow_mut().push_console_entry(ConsoleEntry::warn(
                    format!("Reloading editor plugins failed: {error}"),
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
