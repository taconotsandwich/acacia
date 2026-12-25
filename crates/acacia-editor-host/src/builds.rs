use std::path::Path;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use acacia_editor::project::{
    self, BuildCancelHandle, BuildScriptsParams, EditorProjectError, RouteWorker, RouteWorkerError,
};
use acacia_editor::session::{
    EditorCommandErrorKind, EditorCommandResult, EditorJobId, EditorJobKind, EditorJobStatus, EditorRefreshHint,
    EditorSession, ScriptReloadState,
};
use acacia_editor::state::ConsoleEntry;
use acacia_editor_protocol::{
    build::{BuildReport, BuildResultKind},
    jobs::JobId,
    routes::{LiveRoute, RefreshTarget, Route, RouteSpec, api, route_spec},
};
use serde_json::{Value, json};

mod workers;
use workers::*;
mod script_builder;
pub(crate) use script_builder::ScriptBuilder;
mod completion;
mod player;
mod roles;
pub use roles::BuildRoles;
mod route_runner;
pub(crate) use route_runner::RouteRunner;
mod play_wait;
pub(crate) use play_wait::report_play_build_cancelled;
mod workflow;
pub use player::{BuildStage, PlayerBuild, PlayerBuildOrigin, PlayerBuildReport};
pub use workflow::{BuildFollowUp, BuildUpdate, EditorExtensionReload};

/// How long a wait for a worker lasts before it looks for a cancellation again.
const WORKER_POLL: Duration = Duration::from_millis(15);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BuildKind {
    Scripts,
    NativePlugins,
    Route,
}

struct ActiveBuild {
    job_id: EditorJobId,
    kind: BuildKind,
    /// The roles a script or plugin build builds for, none for a route.
    roles: BuildRoles,
    cancel: BuildCancelHandle,
    worker: Option<JoinHandle<()>>,
    route: Option<ActiveRoute>,
}

/// The Project route the lease's worker process does.
struct ActiveRoute {
    spec: &'static RouteSpec,
    /// Hands the worker the run it works for, once.
    run: Option<std::sync::mpsc::Sender<JobId>>,
}

/// A Project route to start under the lease, and the job that shows it.
struct RouteStart {
    spec: &'static RouteSpec,
    arguments: Value,
    kind: &'static str,
    label: String,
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
        built: BuiltScripts,
        /// Why the server's half did not finish.
        failure: Option<Box<EditorProjectError>>,
        native_changed: bool,
    },
    NativePluginsBuilt {
        job_id: EditorJobId,
    },
    /// A Project route is over, however it ended.
    RouteEnded {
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
            | Self::RouteEnded { job_id }
            | Self::Finished { job_id } => *job_id,
        }
    }
}

#[derive(Default)]
struct BuildCompletions {
    pub events: Vec<BuildEvent>,
    pub refresh_hints: Vec<EditorRefreshHint>,
    native_scripts_failed: bool,
    /// The plugins the editor itself loads were built.
    client_plugins_built: bool,
}

/// Owns the exclusive build lease, worker channels, cancellation, and joins.
/// Completion processing applies reloads and follow-ups after the lease settles.
pub struct BuildService {
    script_tx: std::sync::mpsc::Sender<BuildScriptsMessage>,
    script_rx: std::sync::mpsc::Receiver<BuildScriptsMessage>,
    native_plugin_tx: std::sync::mpsc::Sender<NativePluginBuildCompletion>,
    native_plugin_rx: std::sync::mpsc::Receiver<NativePluginBuildCompletion>,
    route_tx: std::sync::mpsc::Sender<RouteMessage>,
    route_rx: std::sync::mpsc::Receiver<RouteMessage>,
    active: Option<ActiveBuild>,
    follow_up: Option<(EditorJobId, BuildFollowUp)>,
    /// The running player build, and when it started.
    player: Option<(EditorJobId, PlayerBuild, Instant)>,
    /// Player builds that ended since the last poll.
    player_builds: Vec<(Option<EditorJobId>, PlayerBuildReport)>,
    runner: std::sync::Arc<dyn RouteRunner>,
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
        let (route_tx, route_rx) = std::sync::mpsc::channel();
        Self {
            script_tx,
            script_rx,
            native_plugin_tx,
            native_plugin_rx,
            route_tx,
            route_rx,
            active: None,
            follow_up: None,
            player: None,
            player_builds: Vec::new(),
            runner: std::sync::Arc::new(route_runner::CommandRouteRunner),
            script_builder: std::sync::Arc::new(script_builder::CommandScriptBuilder),
            native_script_build: false,
            play_build_failed: false,
        }
    }

    pub fn is_building(&self) -> bool {
        self.active.is_some()
    }

    /// Whether a build is under way, or one that ended waits for the next
    /// poll to hand it over.
    pub(crate) fn has_work(&self) -> bool {
        self.active.is_some() || self.play_build_failed || !self.player_builds.is_empty()
    }

    /// Build the C# scripts of each of `roles` that has any, in one job.
    /// `native_changed` builds the Rust scripts of each role first.
    pub fn start_scripts(
        &mut self,
        session: &mut EditorSession,
        roles: BuildRoles,
        defer_play: bool,
        native_changed: bool,
    ) -> ScriptBuildStart {
        if self.active.is_some() {
            return busy();
        }
        let roles = roles_with_scripts(session, roles, native_changed);
        if !roles.any() {
            return ScriptBuildStart {
                result: EditorCommandResult::succeeded(project::NO_SCRIPT_BUILD_MESSAGE, "scripting", Vec::new()),
                job_id: None,
                worker_started: false,
            };
        }
        let job_id = session.enqueue_job(EditorJobKind::BuildScripts, "Build Scripts");
        session.start_job(job_id);
        if roles.client {
            session.set_script_reload_state(ScriptReloadState::Building);
        }
        match project::prepare_build_scripts_params(session.project_path()) {
            Ok(params) => {
                let cancel = BuildCancelHandle::new();
                let builds = roles.iter().map(|role| BuildScriptsParams { role, ..params.clone() });
                let worker = spawn_build_scripts_thread(
                    self.script_tx.clone(),
                    job_id,
                    builds.collect(),
                    cancel.clone(),
                    self.script_builder.clone(),
                    native_changed,
                );
                self.active = Some(ActiveBuild {
                    job_id,
                    kind: BuildKind::Scripts,
                    roles,
                    cancel,
                    worker: Some(worker),
                    route: None,
                });
                self.follow_up = defer_play.then_some((job_id, BuildFollowUp::Play));
                self.native_script_build = native_changed;
                started(job_id, "Build Scripts started.", "scripting")
            }
            Err(error) => {
                let failed = session.apply_script_build_result(Err(error));
                let kind = failed.error_kind.unwrap_or(EditorCommandErrorKind::ExternalTool);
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
        roles: BuildRoles,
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
            roles,
            cancel.clone(),
        );
        self.active = Some(ActiveBuild {
            job_id,
            kind: BuildKind::NativePlugins,
            roles,
            cancel,
            worker: Some(worker),
            route: None,
        });
        self.follow_up = Some((job_id, follow_up));
        started(job_id, "Build Plugins started.", "build")
    }

    /// Why a player build cannot start now, if it cannot: another build
    /// runs, or a pipeline build's project does not enable platform builds.
    pub fn refuse_platform(&self, session: &EditorSession, origin: PlayerBuildOrigin) -> Option<ScriptBuildStart> {
        if self.active.is_some() {
            return Some(busy());
        }
        if origin == PlayerBuildOrigin::Direct {
            return None;
        }
        let capabilities = acacia_editor::project_capabilities::editor_package_capabilities_for_project(Path::new(
            session.project_path(),
        ));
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
            let errors = vec![refused.result.message.clone()];
            let report = PlayerBuildReport::without_worker(build, BuildResultKind::Failed, Duration::ZERO, errors);
            self.player_builds.push((None, report));
            return refused;
        }
        let PlayerBuild { target, profile, .. } = &build;
        let run = run && target.run_supported;
        let route = RouteStart {
            spec: route_spec(api::PROJECT_BUILD).expect("the registry holds the build route"),
            arguments: build.arguments(run),
            kind: "PlatformBuild",
            label: format!("{} {} ({profile})", if run { "Run" } else { "Build" }, target.label),
        };
        let start = self.start_worker(session, route, imports);
        match start.job_id.filter(|_| start.worker_started) {
            Some(job_id) => self.player = Some((job_id, build, Instant::now())),
            None => {
                let errors = vec![start.result.message.clone()];
                let report = PlayerBuildReport::without_worker(build, BuildResultKind::Failed, Duration::ZERO, errors);
                self.player_builds.push((start.job_id, report));
            }
        }
        start
    }

    /// Start `spec`, a Project route whose work no editor links.
    pub(crate) fn start_route(
        &mut self,
        session: &mut EditorSession,
        spec: &'static RouteSpec,
        arguments: Value,
        imports: Option<&mut crate::import_watcher::ImportWatcher>,
    ) -> ScriptBuildStart {
        if self.active.is_some() {
            return busy();
        }
        let route = RouteStart {
            spec,
            arguments,
            kind: "ProjectRoute",
            label: spec.api.to_owned(),
        };
        self.start_worker(session, route, imports)
    }

    /// Take the free lease for a worker process that does `route`.
    fn start_worker(
        &mut self,
        session: &mut EditorSession,
        route: RouteStart,
        imports: Option<&mut crate::import_watcher::ImportWatcher>,
    ) -> ScriptBuildStart {
        let RouteStart {
            spec,
            arguments,
            kind,
            label,
        } = route;
        let category = route_category(spec);
        let job_id = session.enqueue_job(EditorJobKind::Custom(kind.into()), label);
        session.start_job(job_id);
        let worker = match self.runner.prepare(session.project_path(), spec.api, arguments) {
            Ok(worker) => worker,
            Err(error) => {
                session.fail_job(job_id, EditorCommandErrorKind::ExternalTool, error.to_string());
                return ScriptBuildStart {
                    result: EditorCommandResult::failed(
                        error.to_string(),
                        category,
                        EditorCommandErrorKind::ExternalTool,
                        vec![EditorRefreshHint::Jobs],
                    ),
                    job_id: Some(job_id),
                    worker_started: false,
                };
            }
        };
        session.push_console_entry(ConsoleEntry::info(
            format!("Using acacia CLI: {}", worker.acacia_bin.display()),
            category,
        ));
        let cancel = BuildCancelHandle::new();
        let imports = imports.map(crate::import_watcher::ImportWatcher::build_handoff);
        let message = if imports.as_ref().is_some_and(|imports| !imports.is_ready()) {
            crate::import_watcher::WAITING_FOR_IMPORTS.to_owned()
        } else {
            running_message(spec)
        };
        session.update_job_progress(job_id, 0, message.clone());
        let (run_tx, run_rx) = std::sync::mpsc::channel();
        let worker = spawn_route_thread(
            self.route_tx.clone(),
            job_id,
            worker,
            run_rx,
            cancel.clone(),
            std::sync::Arc::clone(&self.runner),
            imports,
        );
        self.active = Some(ActiveBuild {
            job_id,
            kind: BuildKind::Route,
            roles: BuildRoles::default(),
            cancel,
            worker: Some(worker),
            route: Some(ActiveRoute {
                spec,
                run: Some(run_tx),
            }),
        });
        let mut start = started(job_id, &message, category);
        start.result.refresh_hints.push(EditorRefreshHint::Console);
        start
    }

    /// Hand the worker process that does `job_id` the id of the run it works
    /// for, whose record the session has written by now. Only the first counts.
    pub(crate) fn hand_over_run(&mut self, job_id: EditorJobId, run: &str) {
        let active = self.active.as_mut().filter(|active| active.job_id == job_id);
        if let Some(run_tx) = active
            .and_then(|active| active.route.as_mut())
            .and_then(|route| route.run.take())
        {
            // A worker already cancelled takes no run.
            let _ = run_tx.send(JobId::from_text(run));
        }
    }

    pub fn cancel_job(&mut self, session: &mut EditorSession, job_id: EditorJobId) -> bool {
        let Some((kind, roles)) = self.request_cancel(job_id) else {
            return false;
        };
        // A route makes nothing Play needs, so Play goes on without it.
        if kind != BuildKind::Route && self.take_follow_up(job_id).includes_play() {
            self.play_build_failed = true;
            play_wait::report_play_build_cancelled(session, job_id);
        }
        session.cancel_job(job_id);
        if kind == BuildKind::Scripts && roles.client {
            session.set_script_reload_state(ScriptReloadState::Idle);
        }
        session.push_console_entry(ConsoleEntry::info("Build cancellation requested.", "build"));
        true
    }

    fn poll_completions(&mut self, session: &mut EditorSession) -> BuildCompletions {
        let mut update = BuildCompletions::default();
        self.drain_scripts(session, &mut update);
        self.drain_native_plugins(session, &mut update);
        self.drain_routes(session, &mut update);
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
                PlayerBuildReport::without_worker(build, BuildResultKind::Cancelled, started.elapsed(), Vec::new()),
            ));
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn set_script_builder(&mut self, builder: std::sync::Arc<dyn ScriptBuilder>) {
        self.script_builder = builder;
    }

    #[cfg(any(test, feature = "test-support"))]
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

    /// Whether the client's finished half of the active build is taken over
    /// although the build did not succeed: a server's half that fails or is
    /// cancelled takes nothing from the client's before it, whose output is
    /// already on disk.
    fn keeps_client_half(&self) -> bool {
        self.active.as_ref().is_some_and(|active| active.roles.server)
    }

    fn owns(&self, job_id: EditorJobId, kind: BuildKind) -> bool {
        self.active
            .as_ref()
            .is_some_and(|active| active.job_id == job_id && active.kind == kind)
    }
    fn request_cancel(&mut self, job_id: EditorJobId) -> Option<(BuildKind, BuildRoles)> {
        self.active
            .as_ref()
            .filter(|active| active.job_id == job_id)
            .map(|active| {
                active.cancel.cancel();
                (active.kind, active.roles)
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

/// Those of `roles` for which the open project has scripts to build. An edit of
/// its Rust scripts is an edit of each role's program.
fn roles_with_scripts(session: &EditorSession, roles: BuildRoles, native_changed: bool) -> BuildRoles {
    let project = Path::new(session.project_path());
    BuildRoles {
        client: roles.client && (native_changed || project::project_builds_scripts(project).unwrap_or(true)),
        server: roles.server && (native_changed || project::project_builds_server_scripts(project).unwrap_or(true)),
    }
}

/// The Console category of a route's output.
fn route_category(spec: &RouteSpec) -> &'static str {
    if is_player_build(spec) { "build" } else { "project" }
}

fn running_message(spec: &RouteSpec) -> String {
    if is_player_build(spec) {
        "Building player.".to_owned()
    } else {
        format!("Running {}.", spec.api)
    }
}

fn is_player_build(spec: &RouteSpec) -> bool {
    matches!(spec.route, Route::Live(LiveRoute::BuildPlayer))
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
