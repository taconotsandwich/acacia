use std::path::Path;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use acacia_editor::project::{self, BuildCancelHandle, BuildOutcome};
use acacia_editor::session::{
    EditorCommandErrorKind, EditorCommandResult, EditorJobId, EditorJobKind, EditorJobStatus,
    EditorRefreshHint, EditorSession, ScriptReloadState,
};
use acacia_editor::state::ConsoleEntry;

mod workers;
use workers::*;
mod script_builder;
pub(crate) use script_builder::ScriptBuilder;
mod completion;
mod platform_builder;
mod player;
pub(crate) use platform_builder::PlatformBuilder;
mod play_wait;
pub(crate) use play_wait::report_play_build_cancelled;
mod workflow;
pub use player::{
    BuildStage, PlayerBuild, PlayerBuildOrigin, PlayerBuildReport, PlayerBuildResult,
};
pub use workflow::{BuildFollowUp, BuildUpdate, EditorExtensionReload};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BuildKind {
    Scripts,
    NativePlugins,
    Platform,
}

struct ActiveBuild {
    job_id: EditorJobId,
    kind: BuildKind,
    cancel: BuildCancelHandle,
    worker: Option<JoinHandle<()>>,
}

pub struct ScriptBuildStart {
    pub result: EditorCommandResult,
    pub job_id: Option<EditorJobId>,
    pub worker_started: bool,
}

#[allow(clippy::large_enum_variant)]
enum BuildEvent {
    ScriptsBuilt {
        job_id: EditorJobId,
        outcome: BuildOutcome,
        native_changed: bool,
    },
    NativePluginsBuilt {
        job_id: EditorJobId,
    },
    Finished {
        job_id: EditorJobId,
    },
}

impl BuildEvent {
    pub fn job_id(&self) -> EditorJobId {
        match self {
            Self::ScriptsBuilt { job_id, .. }
            | Self::NativePluginsBuilt { job_id }
            | Self::Finished { job_id } => *job_id,
        }
    }
}

#[derive(Default)]
struct BuildCompletions {
    pub events: Vec<BuildEvent>,
    pub refresh_hints: Vec<EditorRefreshHint>,
    native_scripts_failed: bool,
}

/// Owns the exclusive build lease, worker channels, cancellation, and joins.
/// Completion processing applies reloads and follow-ups after the lease settles.
pub struct BuildService {
    script_tx: std::sync::mpsc::Sender<BuildScriptsCompletion>,
    script_rx: std::sync::mpsc::Receiver<BuildScriptsCompletion>,
    native_plugin_tx: std::sync::mpsc::Sender<NativePluginBuildCompletion>,
    native_plugin_rx: std::sync::mpsc::Receiver<NativePluginBuildCompletion>,
    platform_tx: std::sync::mpsc::Sender<PlatformBuildMessage>,
    platform_rx: std::sync::mpsc::Receiver<PlatformBuildMessage>,
    active: Option<ActiveBuild>,
    follow_up: Option<(EditorJobId, BuildFollowUp)>,
    /// The running player build, and when it started.
    player: Option<(EditorJobId, PlayerBuild, Instant)>,
    /// Player builds that ended since the last poll.
    player_builds: Vec<(Option<EditorJobId>, PlayerBuildReport)>,
    builder: std::sync::Arc<dyn PlatformBuilder>,
    script_builder: std::sync::Arc<dyn ScriptBuilder>,
    native_script_build: bool,
    play_build_failed: bool,
}

impl Default for BuildService {
    fn default() -> Self {
        Self::new()
    }
}

impl BuildService {
    pub fn new() -> Self {
        let (script_tx, script_rx) = std::sync::mpsc::channel();
        let (native_plugin_tx, native_plugin_rx) = std::sync::mpsc::channel();
        let (platform_tx, platform_rx) = std::sync::mpsc::channel();
        Self {
            script_tx,
            script_rx,
            native_plugin_tx,
            native_plugin_rx,
            platform_tx,
            platform_rx,
            active: None,
            follow_up: None,
            player: None,
            player_builds: Vec::new(),
            builder: std::sync::Arc::new(platform_builder::CommandPlatformBuilder),
            script_builder: std::sync::Arc::new(script_builder::CommandScriptBuilder),
            native_script_build: false,
            play_build_failed: false,
        }
    }

    pub fn is_building(&self) -> bool {
        self.active.is_some()
    }

    pub fn start_scripts(
        &mut self,
        session: &mut EditorSession,
        defer_play: bool,
        native_changed: bool,
    ) -> ScriptBuildStart {
        if self.active.is_some() {
            return busy();
        }
        if !native_changed
            && !project::project_builds_scripts(Path::new(session.project_path())).unwrap_or(true)
        {
            return ScriptBuildStart {
                result: EditorCommandResult::succeeded(
                    project::NO_SCRIPT_BUILD_MESSAGE,
                    "scripting",
                    Vec::new(),
                ),
                job_id: None,
                worker_started: false,
            };
        }
        let job_id = session.enqueue_job(EditorJobKind::BuildScripts, "Build Scripts");
        session.start_job(job_id);
        session.set_script_reload_state(ScriptReloadState::Building);
        match project::prepare_build_scripts_params(session.project_path()) {
            Ok(params) => {
                let cancel = BuildCancelHandle::new();
                let worker = spawn_build_scripts_thread(
                    self.script_tx.clone(),
                    job_id,
                    params,
                    cancel.clone(),
                    self.script_builder.clone(),
                    native_changed,
                );
                self.active = Some(ActiveBuild {
                    job_id,
                    kind: BuildKind::Scripts,
                    cancel,
                    worker: Some(worker),
                });
                self.follow_up = defer_play.then_some((job_id, BuildFollowUp::Play));
                self.native_script_build = native_changed;
                started(job_id, "Build Scripts started.", "scripting")
            }
            Err(error) => {
                let failed = session.apply_script_build_result(Err(error));
                let kind = failed
                    .error_kind
                    .unwrap_or(EditorCommandErrorKind::ExternalTool);
                session.fail_job(job_id, kind.clone(), failed.message);
                ScriptBuildStart {
                    result: EditorCommandResult::failed(
                        "Script build failed to start.",
                        "scripting",
                        kind,
                        vec![EditorRefreshHint::Jobs, EditorRefreshHint::Console],
                    ),
                    job_id: Some(job_id),
                    worker_started: false,
                }
            }
        }
    }

    pub fn start_native_plugins(
        &mut self,
        session: &mut EditorSession,
        follow_up: BuildFollowUp,
    ) -> ScriptBuildStart {
        if self.active.is_some() {
            return busy();
        }
        let job_id = session.enqueue_job(EditorJobKind::BuildNativePlugins, "Build Plugins");
        session.start_job(job_id);
        let cancel = BuildCancelHandle::new();
        let worker = spawn_native_plugin_build_thread(
            self.native_plugin_tx.clone(),
            job_id,
            session.project_path().into(),
            cancel.clone(),
        );
        self.active = Some(ActiveBuild {
            job_id,
            kind: BuildKind::NativePlugins,
            cancel,
            worker: Some(worker),
        });
        self.follow_up = Some((job_id, follow_up));
        started(job_id, "Build Plugins started.", "build")
    }

    /// Why a player build cannot start now, if it cannot: another build
    /// runs, or a pipeline build's project does not enable platform builds.
    pub fn refuse_platform(
        &self,
        session: &EditorSession,
        origin: PlayerBuildOrigin,
    ) -> Option<ScriptBuildStart> {
        if self.active.is_some() {
            return Some(busy());
        }
        if origin == PlayerBuildOrigin::Direct {
            return None;
        }
        let capabilities =
            acacia_editor::project_capabilities::editor_package_capabilities_for_project(
                Path::new(session.project_path()),
            );
        (!capabilities.can_open_build_window).then(|| ScriptBuildStart {
            result: EditorCommandResult::failed(
                "acacia-platform-build is not enabled.",
                "build",
                EditorCommandErrorKind::State,
                Vec::new(),
            ),
            job_id: None,
            worker_started: false,
        })
    }

    /// Start `build`, whose build preprocessors passed. Its report follows
    /// on a later poll however it ends, also when it cannot start.
    pub fn start_platform(
        &mut self,
        session: &mut EditorSession,
        build: PlayerBuild,
        run: bool,
        imports: Option<&mut crate::import_watcher::ImportWatcher>,
    ) -> ScriptBuildStart {
        if let Some(refused) = self.refuse_platform(session, build.origin) {
            self.player_builds.push((
                None,
                PlayerBuildReport {
                    build,
                    result: PlayerBuildResult::Failed,
                    duration: Duration::ZERO,
                    errors: vec![refused.result.message.clone()],
                },
            ));
            return refused;
        }
        let PlayerBuild {
            target, profile, ..
        } = &build;
        let run = run && target.run_supported;
        let label = format!(
            "{} {} ({profile})",
            if run { "Run" } else { "Build" },
            target.label
        );
        let job_id = session.enqueue_job(EditorJobKind::Custom("PlatformBuild".into()), label);
        session.start_job(job_id);
        match self
            .builder
            .prepare(session.project_path(), target.token, profile, run)
        {
            Ok(mut params) => {
                params.options.output_path = build.output_path.clone();
                params.options.startup_node_asset = build.startup_node_asset.clone();
                params.options.aot = build.aot;
                params.options.headless = build.headless;
                session.push_console_entry(ConsoleEntry::info(
                    format!("Using acacia CLI: {}", params.acacia_bin.display()),
                    "build",
                ));
                let cancel = BuildCancelHandle::new();
                let imports = imports.map(crate::import_watcher::ImportWatcher::build_handoff);
                let message = if imports.as_ref().is_some_and(|imports| !imports.is_ready()) {
                    crate::import_watcher::WAITING_FOR_IMPORTS
                } else {
                    "Building player."
                };
                session.update_job_progress(job_id, 0, message);
                let worker = spawn_platform_build_thread(
                    self.platform_tx.clone(),
                    job_id,
                    params,
                    cancel.clone(),
                    std::sync::Arc::clone(&self.builder),
                    imports,
                );
                self.active = Some(ActiveBuild {
                    job_id,
                    kind: BuildKind::Platform,
                    cancel,
                    worker: Some(worker),
                });
                self.player = Some((job_id, build, Instant::now()));
                let mut start = started(job_id, message, "build");
                start.result.refresh_hints.push(EditorRefreshHint::Console);
                start
            }
            Err(error) => {
                session.fail_job(
                    job_id,
                    EditorCommandErrorKind::ExternalTool,
                    "Build failed to start.",
                );
                self.player_builds.push((
                    Some(job_id),
                    PlayerBuildReport {
                        build,
                        result: PlayerBuildResult::Failed,
                        duration: Duration::ZERO,
                        errors: vec![error.to_string()],
                    },
                ));
                ScriptBuildStart {
                    result: EditorCommandResult::failed(
                        error.to_string(),
                        "build",
                        EditorCommandErrorKind::ExternalTool,
                        vec![EditorRefreshHint::Jobs],
                    ),
                    job_id: Some(job_id),
                    worker_started: false,
                }
            }
        }
    }

    pub fn cancel_job(&mut self, session: &mut EditorSession, job_id: EditorJobId) -> bool {
        let Some(kind) = self.request_cancel(job_id) else {
            return false;
        };
        if self.take_follow_up(job_id).includes_play() {
            self.play_build_failed = true;
            play_wait::report_play_build_cancelled(session, job_id);
        }
        session.cancel_job(job_id);
        if kind == BuildKind::Scripts {
            session.set_script_reload_state(ScriptReloadState::Idle);
        }
        session.push_console_entry(ConsoleEntry::info("Build cancellation requested.", "build"));
        true
    }

    fn poll_completions(&mut self, session: &mut EditorSession) -> BuildCompletions {
        let mut update = BuildCompletions::default();
        self.drain_scripts(session, &mut update);
        self.drain_native_plugins(session, &mut update);
        self.drain_platform(session, &mut update);
        update
    }

    pub fn shutdown(&mut self) {
        self.follow_up = None;
        if let Some(mut active) = self.active.take() {
            active.cancel.cancel();
            if let Some(worker) = active.worker.take() {
                let _ = worker.join();
            }
        }
        if let Some((job_id, build, started)) = self.player.take() {
            self.player_builds.push((
                Some(job_id),
                PlayerBuildReport {
                    build,
                    result: PlayerBuildResult::Cancelled,
                    duration: started.elapsed(),
                    errors: Vec::new(),
                },
            ));
        }
    }

    #[cfg(test)]
    pub(crate) fn set_script_builder(&mut self, builder: std::sync::Arc<dyn ScriptBuilder>) {
        self.script_builder = builder;
    }

    #[cfg(test)]
    pub(crate) fn join_script_worker(&mut self) {
        if let Some(worker) = self.active.as_mut().and_then(|active| active.worker.take()) {
            worker.join().unwrap();
        }
    }

    pub(crate) fn take_player_builds(&mut self) -> Vec<PlayerBuildReport> {
        std::mem::take(&mut self.player_builds)
            .into_iter()
            .map(|(_, report)| report)
            .collect()
    }

    fn owns(&self, job_id: EditorJobId, kind: BuildKind) -> bool {
        self.active
            .as_ref()
            .is_some_and(|active| active.job_id == job_id && active.kind == kind)
    }
    fn request_cancel(&mut self, job_id: EditorJobId) -> Option<BuildKind> {
        self.active
            .as_ref()
            .filter(|active| active.job_id == job_id)
            .map(|active| {
                active.cancel.cancel();
                active.kind
            })
    }
    fn finish(&mut self, job_id: EditorJobId) {
        let Some(mut active) = self.active.take() else {
            return;
        };
        if active.job_id != job_id {
            self.active = Some(active);
            return;
        }
        if let Some(worker) = active.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Drop for BuildService {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn started(job_id: EditorJobId, message: &str, category: &str) -> ScriptBuildStart {
    ScriptBuildStart {
        result: EditorCommandResult::succeeded(message, category, vec![EditorRefreshHint::Jobs]),
        job_id: Some(job_id),
        worker_started: true,
    }
}
fn busy() -> ScriptBuildStart {
    ScriptBuildStart {
        result: EditorCommandResult::failed(
            "A build is already running.",
            "build",
            EditorCommandErrorKind::State,
            vec![EditorRefreshHint::Jobs],
        ),
        job_id: None,
        worker_started: false,
    }
}
fn job_status(session: &EditorSession, id: EditorJobId) -> Option<EditorJobStatus> {
    session
        .jobs()
        .iter()
        .find(|job| job.id == id)
        .map(|job| job.status.clone())
}
fn changed(update: &mut BuildCompletions, hints: &[EditorRefreshHint]) {
    for hint in hints {
        if !update.refresh_hints.contains(hint) {
            update.refresh_hints.push(hint.clone());
        }
    }
}

#[cfg(test)]
#[path = "tests/builds.rs"]
mod tests;
