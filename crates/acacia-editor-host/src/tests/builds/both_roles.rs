//! Builds of the client's half, the server's half and both in one job.

use super::*;
use crate::play_builds::PendingPlayBuilds;
use acacia_editor::state::ConsoleLevel;
use std::cell::RefCell;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

const CLIENT_AND_SERVER: &[&str] = &["acacia-script-cs"];

/// Hands out what each role's build ends with, and keeps what it was asked.
#[derive(Default)]
struct RoleBuilder {
    client_failure: Mutex<Option<EditorProjectError>>,
    server: ServerHalf,
    requests: Mutex<Vec<(RuntimeRole, bool)>>,
}

#[derive(Default)]
enum ServerHalf {
    #[default]
    Built,
    Fails,
    Panics,
    /// Ends cancelled without the user having asked for it.
    EndsCancelled,
    /// Says that it runs, then waits for its cancellation.
    WaitsForCancel(Mutex<Sender<()>>),
}

impl ScriptBuilder for RoleBuilder {
    fn run(
        &self,
        params: &BuildScriptsParams,
        cancel: &BuildCancelHandle,
        native_changed: bool,
        on_stage: &mut dyn FnMut(&str),
    ) -> Result<BuildOutcome, EditorProjectError> {
        self.requests.lock().unwrap().push((params.role, native_changed));
        on_stage("Compiling scripts.");
        if params.role == RuntimeRole::Client {
            return self
                .client_failure
                .lock()
                .unwrap()
                .take()
                .map_or_else(|| Ok(outcome(RuntimeRole::Client)), Err);
        }
        match &self.server {
            ServerHalf::Built => Ok(outcome(RuntimeRole::Server)),
            ServerHalf::Fails => Err(EditorProjectError::ServerBuildFailed(Box::new(
                EditorProjectError::DotnetBuildFailed("CS0103".into()),
            ))),
            ServerHalf::Panics => panic!("the fixture's server build panics"),
            ServerHalf::EndsCancelled => Err(EditorProjectError::BuildCancelled),
            ServerHalf::WaitsForCancel(running) => {
                running.lock().unwrap().send(()).unwrap();
                while !cancel.is_cancelled() {
                    std::thread::yield_now();
                }
                Err(EditorProjectError::BuildCancelled)
            }
        }
    }
}

fn outcome(role: RuntimeRole) -> BuildOutcome {
    let output_dir = std::path::PathBuf::from("/tmp").join(role.as_str());
    BuildOutcome {
        script_assembly_path: Some(output_dir.join("GameAssembly.dll")),
        output_dir,
        editor_metadata: (role == RuntimeRole::Client).then(|| project::EditorScriptMetadata {
            behaviors: Vec::new(),
            reference_metadata: acacia_editor::state::SerializedReferenceEditorMetadata::from_field_map(
                &Default::default(),
            ),
            descriptor_warning: None,
            descriptor_level: None,
        }),
        info_message: format!("Built the {}'s scripts.", role.as_str()),
    }
}

fn write_manifest(project: &Path, packages: &[&str], tables: &str) {
    std::fs::write(
        project.join("acacia.toml"),
        format!(
            "[project]\nname = \"roles\"\n[engine]\nversion = \"0.1.0\"\n\
             [engine.packages]\nenabled = {packages:?}\n{tables}"
        ),
    )
    .unwrap();
}

struct Fixture {
    project: tempfile::TempDir,
    session: RefCell<EditorSession>,
    service: BuildService,
    builder: Arc<RoleBuilder>,
}

impl Fixture {
    fn new(builder: RoleBuilder) -> Self {
        Self::with_manifest(builder, CLIENT_AND_SERVER, "")
    }

    fn with_manifest(builder: RoleBuilder, packages: &[&str], tables: &str) -> Self {
        crate::initialize_editor_registry();
        let project = tempfile::tempdir().unwrap();
        write_manifest(project.path(), packages, tables);
        let mut state = acacia_editor::state::EditorState::default();
        state.set_project("Roles", project.path().display().to_string(), "Loaded");
        let builder = Arc::new(builder);
        let mut service = BuildService::new();
        service.set_script_builder(builder.clone());
        Self {
            project,
            session: RefCell::new(EditorSession::from_state(state)),
            service,
            builder,
        }
    }

    /// The same, over a session that opened the project: a client's build then
    /// refreshes its assets.
    fn opened(builder: RoleBuilder) -> Self {
        let mut fixture = Self::new(builder);
        let (session, _) = EditorSession::open_project(fixture.project.path(), None).unwrap();
        fixture.session = RefCell::new(session);
        fixture
    }

    fn start(&mut self, roles: BuildRoles, native_changed: bool) -> EditorJobId {
        let start = self
            .service
            .start_scripts(&mut self.session.borrow_mut(), roles, true, native_changed);
        assert!(start.worker_started, "{}", start.result.message);
        start.job_id.unwrap()
    }

    /// Wait for the worker, then complete its build as the editor's tick does.
    fn finish(&mut self) -> BuildUpdate {
        self.service.join_script_worker();
        let mut update = self.service.poll(&mut self.session.borrow_mut());
        update.complete_script_builds(&self.session, || panic!("no Play session is active"));
        self.service
            .continue_pending_builds(&mut self.session.borrow_mut(), &mut update);
        assert!(!self.service.is_building());
        update
    }

    fn requests(&self) -> Vec<(RuntimeRole, bool)> {
        std::mem::take(&mut self.builder.requests.lock().unwrap())
    }

    fn job(&self) -> (EditorJobStatus, String) {
        let jobs = self.session.borrow().jobs();
        let [job] = jobs.as_slice() else {
            panic!("one build is one job, not {jobs:?}");
        };
        (job.status.clone(), job.message.clone())
    }

    fn reload_state(&self) -> ScriptReloadState {
        self.session.borrow().script_reload_state()
    }

    fn errors(&self) -> Vec<String> {
        self.session
            .borrow()
            .snapshot()
            .console_entries
            .iter()
            .filter(|entry| entry.level == ConsoleLevel::Error)
            .map(|entry| entry.message.clone())
            .collect()
    }
}

/// The stages and the completion a script build thread sends for `roles`.
fn worker_messages(roles: BuildRoles) -> (Vec<String>, BuildScriptsCompletion, Vec<(RuntimeRole, bool)>) {
    let (tx, rx): (_, Receiver<BuildScriptsMessage>) = channel();
    let builder = Arc::new(RoleBuilder::default());
    let builds = roles.iter().map(|role| BuildScriptsParams {
        project_dir: "/tmp".into(),
        role,
    });
    let job_id = EditorJobId::from_u64(5);
    spawn_build_scripts_thread(
        tx,
        job_id,
        builds.collect(),
        BuildCancelHandle::new(),
        builder.clone(),
        true,
    )
    .join()
    .unwrap();
    let mut stages = Vec::new();
    let mut done = None;
    for message in rx {
        match message {
            BuildScriptsMessage::Stage { job_id: id, stage } => {
                assert_eq!(id, job_id);
                stages.push(stage);
            }
            BuildScriptsMessage::Done(completion) => assert!(done.replace(*completion).is_none()),
        }
    }
    let requests = std::mem::take(&mut *builder.requests.lock().unwrap());
    (stages, done.unwrap(), requests)
}

#[test]
fn a_stage_names_its_role_only_beside_the_other_roles() {
    let client = (RuntimeRole::Client, true);
    let server = (RuntimeRole::Server, true);
    for (roles, stages, requests) in [
        (BuildRoles::CLIENT, vec!["Compiling scripts."], vec![client]),
        (BuildRoles::SERVER, vec!["Compiling scripts."], vec![server]),
        (
            BuildRoles::BOTH,
            vec!["Client: Compiling scripts.", "Server: Compiling scripts."],
            vec![client, server],
        ),
    ] {
        let (shown, done, asked) = worker_messages(roles);
        assert_eq!(shown, stages);
        assert_eq!(asked, requests, "each half builds the edited Rust scripts");
        assert!(done.failure.is_none());
        assert_eq!(
            done.built,
            BuiltScripts {
                client: roles.client.then(|| outcome(RuntimeRole::Client)),
                server: roles.server.then(|| outcome(RuntimeRole::Server)),
            }
        );
    }
}

#[test]
fn both_roles_are_one_job_whose_client_half_the_editor_takes_over() {
    for (native, message) in [
        (false, "C# scripts built. The server's C# scripts built."),
        (true, "Scripts built. The server's scripts built."),
    ] {
        let mut f = Fixture::new(RoleBuilder::default());
        f.start(BuildRoles::BOTH, native);
        assert_eq!(f.reload_state(), ScriptReloadState::Building);
        let update = f.finish();
        assert_eq!(
            f.requests(),
            [(RuntimeRole::Client, native), (RuntimeRole::Server, native)]
        );
        assert_eq!(f.job(), (EditorJobStatus::Succeeded, message.into()));
        assert_eq!(f.reload_state(), ScriptReloadState::Idle);
        let reload = update
            .extension_reload
            .expect("the editor reloads the client's scripts");
        assert_eq!(reload.assembly, outcome(RuntimeRole::Client).script_assembly_path);
        let report = f.session.borrow().jobs()[0].result.clone().unwrap();
        assert_eq!(report["message"], "Built the client's scripts.");
        assert!(update.enter_play);
        assert!(!update.play_build_failed);
        assert!(!update.native_scripts_failed);
        assert!(f.errors().is_empty());
    }
}

#[test]
fn a_server_half_that_fails_leaves_the_editor_the_clients() {
    for (server, native, reason) in [
        (ServerHalf::Fails, false, "CS0103"),
        (ServerHalf::Fails, true, "CS0103"),
        (ServerHalf::Panics, true, "the script build thread panicked"),
    ] {
        let mut f = Fixture::new(RoleBuilder {
            server,
            ..RoleBuilder::default()
        });
        f.start(BuildRoles::BOTH, native);
        let update = f.finish();
        let (status, message) = f.job();
        assert_eq!(status, EditorJobStatus::Failed);
        assert!(message.contains("the server build failed"), "{message}");
        assert!(message.contains(reason), "{message}");
        assert_eq!(f.errors().len(), 1, "{:?}", f.errors());
        assert!(update.extension_reload.is_some());
        assert_eq!(f.reload_state(), ScriptReloadState::Idle);
        assert_eq!(
            update.native_scripts_failed, native,
            "the server's Rust scripts are still to build"
        );
        assert!(update.play_build_failed);
        assert!(!update.enter_play);
    }
}

#[test]
fn a_client_half_that_fails_ends_the_build_before_the_servers() {
    let mut f = Fixture::new(RoleBuilder {
        client_failure: Mutex::new(Some(EditorProjectError::DotnetBuildFailed("CS0246".into()))),
        ..RoleBuilder::default()
    });
    f.start(BuildRoles::BOTH, true);
    let update = f.finish();
    assert_eq!(f.requests(), [(RuntimeRole::Client, true)]);
    let (status, message) = f.job();
    assert_eq!(status, EditorJobStatus::Failed);
    assert!(message.contains("CS0246") && !message.contains("server"), "{message}");
    assert!(update.extension_reload.is_none());
    assert_eq!(f.reload_state(), ScriptReloadState::ReloadFailed);
    assert!(update.native_scripts_failed);
    assert!(update.play_build_failed);
}

#[test]
fn cancelling_the_server_half_ends_the_job_and_keeps_the_clients() {
    let (running_tx, running) = channel();
    let mut f = Fixture::opened(RoleBuilder {
        server: ServerHalf::WaitsForCancel(Mutex::new(running_tx)),
        ..RoleBuilder::default()
    });
    let job_id = f.start(BuildRoles::BOTH, false);
    running.recv().unwrap();
    assert!(f.service.cancel_job(&mut f.session.borrow_mut(), job_id));
    let update = f.finish();
    assert_eq!(f.job().0, EditorJobStatus::Cancelled);
    assert!(update.extension_reload.is_some());
    let mut client = Fixture::opened(RoleBuilder::default());
    client.start(BuildRoles::CLIENT, false);
    assert_eq!(
        update.refresh_hints,
        client.finish().refresh_hints,
        "the panels show the client's half as after a build of it alone"
    );
    assert!(update.refresh_hints.contains(&EditorRefreshHint::Assets));
    assert_eq!(f.reload_state(), ScriptReloadState::Idle);
    assert!(!update.enter_play);
    assert!(update.play_build_failed);
    assert_eq!(f.errors(), ["Play did not start because Build Scripts was cancelled."]);
}

#[test]
fn a_server_half_that_ends_cancelled_ends_the_wait_for_play() {
    let mut f = Fixture::new(RoleBuilder {
        server: ServerHalf::EndsCancelled,
        ..RoleBuilder::default()
    });
    f.start(BuildRoles::BOTH, false);
    let update = f.finish();
    assert_eq!(f.job().0, EditorJobStatus::Cancelled);
    assert!(update.extension_reload.is_some());
    assert!(!update.enter_play);
    assert!(update.play_build_failed);
    assert_eq!(f.errors(), ["Play did not start because Build Scripts was cancelled."]);
}

#[test]
fn play_waits_for_a_script_build_then_for_the_plugins_it_leaves_out() {
    let mut f = Fixture::new(RoleBuilder::default());
    let scripts = f
        .service
        .start_scripts(&mut f.session.borrow_mut(), BuildRoles::CLIENT, false, false);
    let pending = PendingPlayBuilds {
        scripts: BuildRoles::BOTH,
        native_plugins: BuildRoles::CLIENT,
    };
    let waited = f.service.reuse_for_play(&f.session.borrow(), pending, true);
    assert_eq!(waited.unwrap().job_id, scripts.job_id);

    f.service.join_script_worker();
    let mut update = f.service.poll(&mut f.session.borrow_mut());
    update.complete_script_builds(&f.session, || panic!("no Play session is active"));
    f.service
        .continue_pending_builds(&mut f.session.borrow_mut(), &mut update);
    assert!(!update.enter_play);
    let active = f.service.active.as_ref().expect("the plugins are built next");
    assert!(f.service.owns(active.job_id, BuildKind::NativePlugins));
    assert_eq!(active.roles, BuildRoles::CLIENT);
    assert_eq!(f.requests(), [(RuntimeRole::Client, false)]);

    f.service.join_script_worker();
    let mut update = f.service.poll(&mut f.session.borrow_mut());
    f.service
        .continue_pending_builds(&mut f.session.borrow_mut(), &mut update);
    assert!(!update.enter_play);

    let update = f.finish();
    assert!(update.enter_play);
    assert_eq!(f.requests(), [(RuntimeRole::Server, false)]);
    let labels: Vec<_> = f.session.borrow().jobs().into_iter().map(|job| job.label).collect();
    assert_eq!(labels, ["Build Scripts", "Build Plugins", "Build Scripts"]);
}

#[test]
fn cancelling_the_build_play_waits_for_ends_the_wait() {
    let mut f = Fixture::opened(RoleBuilder::default());
    let scripts = f
        .service
        .start_scripts(&mut f.session.borrow_mut(), BuildRoles::CLIENT, false, false);
    let pending = PendingPlayBuilds {
        scripts: BuildRoles::CLIENT,
        native_plugins: BuildRoles::CLIENT,
    };
    assert!(f.service.reuse_for_play(&f.session.borrow(), pending, true).is_some());
    assert!(
        f.service
            .cancel_job(&mut f.session.borrow_mut(), scripts.job_id.unwrap())
    );
    let update = f.finish();
    assert!(update.play_build_failed);
    assert!(!update.enter_play);
    assert_eq!(f.errors(), ["Play did not start because Build Scripts was cancelled."]);
}

#[test]
fn a_build_of_the_server_alone_leaves_the_editors_scripts_as_they_are() {
    let (running_tx, running) = channel();
    for (server, cancel, status) in [
        (ServerHalf::Built, false, EditorJobStatus::Succeeded),
        (ServerHalf::Fails, false, EditorJobStatus::Failed),
        (ServerHalf::EndsCancelled, false, EditorJobStatus::Cancelled),
        (
            ServerHalf::WaitsForCancel(Mutex::new(running_tx)),
            true,
            EditorJobStatus::Cancelled,
        ),
    ] {
        let mut f = Fixture::new(RoleBuilder {
            server,
            ..RoleBuilder::default()
        });
        f.session
            .borrow_mut()
            .set_script_reload_state(ScriptReloadState::ReloadPending);
        let job_id = f.start(BuildRoles::SERVER, false);
        assert_eq!(f.reload_state(), ScriptReloadState::ReloadPending);
        if cancel {
            running.recv().unwrap();
            assert!(f.service.cancel_job(&mut f.session.borrow_mut(), job_id));
        }
        let update = f.finish();
        assert_eq!(f.requests(), [(RuntimeRole::Server, false)]);
        assert_eq!(f.job().0, status);
        assert_eq!(f.reload_state(), ScriptReloadState::ReloadPending, "{status:?}");
        assert!(update.extension_reload.is_none());
        assert!(!update.native_scripts_failed);
        let succeeded = status == EditorJobStatus::Succeeded;
        assert_eq!(update.enter_play, succeeded);
        assert_eq!(update.play_build_failed, !succeeded);
        if succeeded {
            let report = f.session.borrow().jobs()[0].result.clone().unwrap();
            assert_eq!(report["message"], "Built the server's scripts.");
        }
    }
}

#[test]
fn a_role_with_no_scripts_is_left_out_of_the_build() {
    let editor_plugin = "[editor_plugins]\ntools = { path = \"tools\" }\n";
    let both = [(RuntimeRole::Client, false), (RuntimeRole::Server, false)];
    let edited = [(RuntimeRole::Client, true), (RuntimeRole::Server, true)];
    for (packages, tables, roles, native_changed, built) in [
        (CLIENT_AND_SERVER, "", BuildRoles::BOTH, false, &both[..]),
        (&[], editor_plugin, BuildRoles::BOTH, false, &both[..1]),
        (&[], editor_plugin, BuildRoles::SERVER, false, &[]),
        (&["acacia-script-rs"], "", BuildRoles::BOTH, true, &edited[..]),
        (&["acacia-script-rs"], "", BuildRoles::CLIENT, true, &edited[..1]),
        (&["acacia-script-rs"], "", BuildRoles::SERVER, true, &edited[1..]),
        (&[], "", BuildRoles::BOTH, false, &[]),
    ] {
        let mut f = Fixture::with_manifest(RoleBuilder::default(), packages, tables);
        let start = f
            .service
            .start_scripts(&mut f.session.borrow_mut(), roles, false, native_changed);
        assert!(start.result.is_success(), "{}", start.result.message);
        assert_eq!(
            start.worker_started,
            !built.is_empty(),
            "{packages:?} {tables} {roles:?}"
        );
        if start.worker_started {
            f.finish();
        } else {
            assert_eq!(start.result.message, project::NO_SCRIPT_BUILD_MESSAGE);
            assert!(f.session.borrow().jobs().is_empty());
        }
        assert_eq!(f.requests(), built, "{packages:?} {tables} {roles:?}");
    }
}

#[test]
fn a_plugin_build_reloads_the_editors_only_with_the_clients_half() {
    let failed = || {
        Err(NativePluginBuildFailure::Message(
            "the server build failed: E0425".into(),
        ))
    };
    let cancelled = || Err(NativePluginBuildFailure::Cancelled);
    for (roles, client_built, result, stopped, status, reloads) in [
        (BuildRoles::CLIENT, true, Ok(1), false, EditorJobStatus::Succeeded, true),
        (BuildRoles::CLIENT, true, Ok(1), true, EditorJobStatus::Cancelled, false),
        (
            BuildRoles::CLIENT,
            false,
            failed(),
            false,
            EditorJobStatus::Failed,
            false,
        ),
        (
            BuildRoles::SERVER,
            false,
            Ok(1),
            false,
            EditorJobStatus::Succeeded,
            false,
        ),
        (BuildRoles::BOTH, true, Ok(2), false, EditorJobStatus::Succeeded, true),
        (BuildRoles::BOTH, true, failed(), false, EditorJobStatus::Failed, true),
        (BuildRoles::BOTH, false, failed(), false, EditorJobStatus::Failed, false),
        (
            BuildRoles::BOTH,
            true,
            cancelled(),
            false,
            EditorJobStatus::Cancelled,
            true,
        ),
        (
            BuildRoles::BOTH,
            true,
            cancelled(),
            true,
            EditorJobStatus::Cancelled,
            true,
        ),
    ] {
        let mut f = Fixture::new(RoleBuilder::default());
        let mut session = f.session.borrow_mut();
        let job_id = session.enqueue_job(EditorJobKind::BuildNativePlugins, "Build Plugins");
        session.start_job(job_id);
        f.service.active = Some(ActiveBuild {
            job_id,
            kind: BuildKind::NativePlugins,
            roles,
            cancel: BuildCancelHandle::new(),
            worker: None,
            route: None,
        });
        f.service.follow_up = Some((job_id, BuildFollowUp::Play));
        if stopped {
            assert!(f.service.cancel_job(&mut session, job_id));
        }
        f.service
            .native_plugin_tx
            .send(NativePluginBuildCompletion {
                job_id,
                client_built,
                result,
            })
            .unwrap();
        let update = f.service.poll(&mut session);
        assert_eq!(job_status(&session, job_id), Some(status.clone()));
        assert_eq!(update.extension_reload.is_some(), reloads, "{roles:?} {status:?}");
        assert_eq!(update.enter_play, status == EditorJobStatus::Succeeded);
        assert_eq!(update.play_build_failed, status != EditorJobStatus::Succeeded);
        assert!(!f.service.is_building());
    }
}

/// How a plugin build of the project with `tables` ends for `roles`.
fn plugin_build(tables: &str, roles: BuildRoles, cancel: BuildCancelHandle) -> NativePluginBuildCompletion {
    let f = Fixture::with_manifest(RoleBuilder::default(), &[], tables);
    let (tx, rx) = channel();
    spawn_native_plugin_build_thread(tx, EditorJobId::from_u64(6), f.project.path().to_owned(), roles, cancel)
        .join()
        .unwrap();
    rx.recv().unwrap()
}

#[test]
fn a_plugin_build_tells_which_role_failed_and_whether_the_clients_half_was_built() {
    let missing = "[native_plugins]\ngame = { path = \"missing\", importers = false }\n";
    for (roles, names_server) in [
        (BuildRoles::CLIENT, false),
        (BuildRoles::SERVER, true),
        (BuildRoles::BOTH, false),
    ] {
        let done = plugin_build(missing, roles, BuildCancelHandle::new());
        assert!(!done.client_built);
        let Err(NativePluginBuildFailure::Message(message)) = done.result else {
            panic!("a plugin without a crate cannot be built");
        };
        assert_eq!(
            message.starts_with("the server build failed: "),
            names_server,
            "{message}"
        );
    }

    let done = plugin_build("", BuildRoles::CLIENT, BuildCancelHandle::new());
    assert!(done.client_built);
    assert!(matches!(done.result, Ok(0)), "the prebuilt child needs no build");

    for (roles, client_built) in [(BuildRoles::SERVER, false), (BuildRoles::BOTH, true)] {
        let cancel = BuildCancelHandle::new();
        cancel.cancel();
        let done = plugin_build("", roles, cancel);
        assert_eq!(done.client_built, client_built, "{roles:?}");
        assert!(matches!(done.result, Err(NativePluginBuildFailure::Cancelled)));
    }
}
