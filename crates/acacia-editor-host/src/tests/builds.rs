use super::*;
use crate::test_support::route_runner::{failed, fixture_runner};
use acacia_asset::RuntimeRole;
use acacia_editor::project::{BuildOutcome, ScriptBuildProgress};

#[test]
fn finishing_only_releases_the_matching_build() {
    let first = EditorJobId::from_u64(7);
    let other = EditorJobId::from_u64(8);
    let mut work = BuildService::new();
    work.active = Some(ActiveBuild {
        job_id: first,
        kind: BuildKind::Scripts,
        roles: BuildRoles::CLIENT,
        cancel: BuildCancelHandle::new(),
        worker: None,
        route: None,
    });

    work.finish(other);
    assert!(work.owns(first, BuildKind::Scripts));

    work.finish(first);
    assert!(work.active.is_none());
}

#[test]
fn cancelled_build_discards_a_late_success() {
    crate::initialize_editor_registry();
    let mut session = EditorSession::new();
    let job_id = session.enqueue_job(EditorJobKind::BuildNativePlugins, "Build Plugins");
    session.start_job(job_id);
    let mut work = BuildService::new();
    work.active = Some(ActiveBuild {
        job_id,
        kind: BuildKind::NativePlugins,
        roles: BuildRoles::CLIENT,
        cancel: BuildCancelHandle::new(),
        worker: None,
        route: None,
    });

    work.follow_up = Some((job_id, BuildFollowUp::ScriptsThenPlay(BuildRoles::CLIENT)));
    assert!(work.cancel_job(&mut session, job_id));
    assert!(work.follow_up.is_none());
    assert!(work.is_building());
    work.native_plugin_tx
        .send(NativePluginBuildCompletion {
            job_id,
            client_built: true,
            result: Ok(1),
        })
        .unwrap();
    let update = work.poll_completions(&mut session);

    assert!(matches!(update.events.as_slice(), [BuildEvent::Finished { job_id: id }] if *id == job_id));
    assert_eq!(job_status(&session, job_id), Some(EditorJobStatus::Cancelled));
    assert!(!work.is_building());
}

#[test]
fn stale_completion_cannot_finish_a_different_build() {
    crate::initialize_editor_registry();
    let mut session = EditorSession::new();
    let stale = session.enqueue_job(EditorJobKind::BuildNativePlugins, "Old build");
    let current = session.enqueue_job(EditorJobKind::BuildNativePlugins, "Current build");
    session.start_job(current);
    let mut work = BuildService::new();
    work.active = Some(ActiveBuild {
        job_id: current,
        kind: BuildKind::NativePlugins,
        roles: BuildRoles::CLIENT,
        cancel: BuildCancelHandle::new(),
        worker: None,
        route: None,
    });
    work.native_plugin_tx
        .send(NativePluginBuildCompletion {
            job_id: stale,
            client_built: true,
            result: Ok(1),
        })
        .unwrap();

    let update = work.poll_completions(&mut session);

    assert!(update.events.is_empty());
    assert_eq!(job_status(&session, current), Some(EditorJobStatus::Running));
    assert!(work.owns(current, BuildKind::NativePlugins));
}

#[test]
fn cancellation_retains_the_lease_until_the_worker_settles() {
    let job_id = EditorJobId::from_u64(9);
    let mut work = BuildService::new();
    work.active = Some(ActiveBuild {
        job_id,
        kind: BuildKind::Route,
        roles: BuildRoles::default(),
        cancel: BuildCancelHandle::new(),
        worker: None,
        route: None,
    });

    assert_eq!(
        work.request_cancel(job_id),
        Some((BuildKind::Route, BuildRoles::default()))
    );
    assert!(work.owns(job_id, BuildKind::Route));

    work.finish(job_id);
    assert!(work.active.is_none());
}

#[test]
fn shutdown_cancels_and_joins_the_active_worker() {
    let job_id = EditorJobId::from_u64(10);
    let mut work = BuildService::new();
    let cancel = BuildCancelHandle::new();
    let worker_cancel = cancel.clone();
    let (settled_tx, settled_rx) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        while !worker_cancel.is_cancelled() {
            std::thread::yield_now();
        }
        settled_tx.send(()).expect("report settled worker");
    });
    work.active = Some(ActiveBuild {
        job_id,
        kind: BuildKind::Route,
        roles: BuildRoles::default(),
        cancel,
        worker: Some(worker),
        route: None,
    });

    work.shutdown();

    settled_rx
        .try_recv()
        .expect("shutdown must wait for the cancelled worker");
    assert!(work.active.is_none());
}

fn web_build() -> PlayerBuild {
    PlayerBuild::new(acacia_engine_packages::platform_build_target("web").unwrap(), "dev")
}

#[test]
fn profile_payload_preserves_the_fields_of_build_profile() {
    use acacia_editor_protocol::build::{BuildConfiguration, BuildProfile, BuildProfileId, BuildTarget};
    let profile = BuildProfile {
        id: BuildProfileId("linux-release".into()),
        name: "Linux".into(),
        target: BuildTarget::Linux,
        configuration: BuildConfiguration::Release,
        role: acacia_asset::RuntimeRole::Server,
        output_path: "artifacts/player".into(),
        startup_node_asset: "assets/start.acacia".into(),
        development: false,
        aot: Some(true),
    };
    let mut build = PlayerBuild::new(
        acacia_engine_packages::platform_build_target("linux").unwrap(),
        "release",
    );
    build.output_path = Some(profile.output_path.clone());
    build.startup_node_asset = Some(profile.startup_node_asset.clone());
    build.role = profile.role;
    for choice in [None, Some(false), Some(true)] {
        let profile = BuildProfile {
            aot: choice,
            ..profile.clone()
        };
        build.aot = profile.aot;
        let json = build.to_json();
        assert_eq!(json["outputPath"], profile.output_path);
        assert_eq!(json["startupNodeAsset"], profile.startup_node_asset);
        assert_eq!(json["aot"], serde_json::json!(profile.aot));
        assert_eq!(json["role"], profile.role.as_str());
    }
}

#[test]
fn player_build_and_report_payloads_emit_canonical_protocol_json() {
    use acacia_editor_protocol::build::{
        BuildConfiguration, BuildProfile, BuildProfileId, BuildReport, BuildResultKind, BuildStageTiming, BuildTarget,
        BundleSizeGroup, BundleSizeSummary,
    };
    let mut build = PlayerBuild::new(
        acacia_engine_packages::platform_build_target("ios-sim").unwrap(),
        "release",
    );
    build.role = RuntimeRole::Server;
    build.output_path = Some("artifacts/player".into());
    build.startup_node_asset = Some("assets/scenes/start.acacia".into());
    build.aot = Some(true);

    let decoded_profile: BuildProfile = serde_json::from_value(build.to_json()).expect("canonical BuildProfile JSON");
    assert_eq!(
        decoded_profile,
        BuildProfile {
            id: BuildProfileId("ios-sim-release-server".into()),
            name: "iOS Simulator".into(),
            target: BuildTarget::IosSimulator,
            configuration: BuildConfiguration::Release,
            role: RuntimeRole::Server,
            output_path: "artifacts/player".into(),
            startup_node_asset: "assets/scenes/start.acacia".into(),
            development: false,
            aot: Some(true),
        }
    );

    let expected_report = BuildReport {
        profile: decoded_profile.id.clone(),
        result: BuildResultKind::Succeeded,
        output_path: "artifacts/player".into(),
        executable_path: Some("artifacts/player/game".into()),
        duration: Duration::from_millis(1250),
        warnings: vec!["unused shader pass".into()],
        errors: Vec::new(),
        stages: vec![BuildStageTiming {
            stage: "compile_runtime".into(),
            component: "runtime".into(),
            action: "compile engine runtime".into(),
            duration: Duration::from_millis(950),
        }],
        bundle_size: Some(BundleSizeSummary {
            root: "artifacts/player".into(),
            exe_bytes: 4096,
            static_lib_bytes: Some(256),
            scripts_bytes: 2048,
            data_bytes: 1024,
            groups: vec![BundleSizeGroup {
                name: "groups/default.group".into(),
                bytes: 512,
            }],
            other_bytes: 128,
            total_bytes: 7552,
        }),
    };
    let payload = PlayerBuildReport {
        build,
        report: expected_report.clone(),
    }
    .to_json("stage", "postprocess");
    assert_eq!(payload["stage"], "postprocess");
    assert_eq!(payload["report"]["bundleSize"]["staticLibBytes"], 256);
    assert_eq!(payload["report"]["stages"][0]["durationMs"], 950.0);
    let decoded_report: BuildReport =
        serde_json::from_value(payload["report"].clone()).expect("canonical BuildReport JSON");
    assert_eq!(decoded_report, expected_report);
}

/// A player build of the web target whose worker is running.
fn running_player_build(session: &mut EditorSession, work: &mut BuildService) -> EditorJobId {
    let job_id = session.enqueue_job(EditorJobKind::Custom("PlatformBuild".into()), "Build Web (dev)");
    session.start_job(job_id);
    work.active = Some(ActiveBuild {
        job_id,
        kind: BuildKind::Route,
        roles: BuildRoles::default(),
        cancel: BuildCancelHandle::new(),
        worker: None,
        route: Some(ActiveRoute {
            spec: route_spec(api::PROJECT_BUILD).unwrap(),
            run: None,
        }),
    });
    work.player = Some((job_id, web_build(), Instant::now()));
    job_id
}

#[test]
fn shutdown_keeps_a_cancelled_player_report_for_postprocessing() {
    crate::initialize_editor_registry();
    let mut session = EditorSession::new();
    let mut work = BuildService::new();
    let job_id = running_player_build(&mut session, &mut work);
    let cancel = work.active.as_ref().unwrap().cancel.clone();
    let tx = work.route_tx.clone();
    work.active.as_mut().unwrap().worker = Some(std::thread::spawn(move || {
        while !cancel.is_cancelled() {
            std::thread::yield_now();
        }
        tx.send(RouteMessage::Done {
            job_id,
            result: Err(RouteWorkerError::Cancelled),
        })
        .unwrap();
    }));

    work.shutdown();

    assert!(!work.is_building());
    let reports = work.take_player_builds();
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].build, web_build());
    assert_eq!(reports[0].report.result, BuildResultKind::Cancelled);
    work.shutdown();
    assert!(work.player_builds.is_empty());
}

#[test]
fn an_ended_player_build_reports_how_it_ended() {
    crate::initialize_editor_registry();
    let mut session = EditorSession::new();
    let mut work = BuildService::new();
    let made = |result, errors| BuildReport {
        warnings: vec!["unused asset".into()],
        ..PlayerBuildReport::without_worker(web_build(), result, Duration::from_secs(3), errors).report
    };
    let built = made(BuildResultKind::Succeeded, Vec::new());
    let broken = made(BuildResultKind::Failed, vec!["link failed".into()]);
    let endings = [
        (Ok(json!(built)), Some(built), BuildResultKind::Succeeded, Vec::new()),
        (
            Err(RouteWorkerError::RouteFailed {
                message: "The build failed.".into(),
                value: Some(json!(broken)),
            }),
            Some(broken),
            BuildResultKind::Failed,
            vec!["link failed".to_owned()],
        ),
        (
            Err(failed("no toolchain")),
            None,
            BuildResultKind::Failed,
            vec!["no toolchain".to_owned()],
        ),
        (
            Err(RouteWorkerError::Cancelled),
            None,
            BuildResultKind::Cancelled,
            Vec::new(),
        ),
    ];

    for (result, made, ended, errors) in endings {
        let job_id = running_player_build(&mut session, &mut work);
        work.route_tx.send(RouteMessage::Done { job_id, result }).unwrap();
        work.poll_completions(&mut session);

        let reports = std::mem::take(&mut work.player_builds);
        let [(id, report)] = reports.as_slice() else {
            panic!("one report per ended build, not {reports:?}");
        };
        assert_eq!(*id, Some(job_id));
        assert_eq!(
            (&report.build, report.report.result, &report.report.errors),
            (&web_build(), ended, &errors)
        );
        if let Some(made) = made {
            assert_eq!(report.report, made, "the worker's report is the build's");
        }
        assert!(work.player.is_none());
        assert!(!work.is_building());
    }
}

#[test]
fn waiting_for_one_player_build_preserves_other_completion_reports() {
    crate::initialize_editor_registry();
    let session = std::cell::RefCell::new(EditorSession::new());
    let mut work = BuildService::new();
    let older = session
        .borrow_mut()
        .enqueue_job(EditorJobKind::Custom("old".into()), "Old");
    work.player_builds.push((
        Some(older),
        PlayerBuildReport::without_worker(
            web_build(),
            BuildResultKind::Failed,
            Duration::ZERO,
            vec!["older".into()],
        ),
    ));
    let job_id = running_player_build(&mut session.borrow_mut(), &mut work);
    work.route_tx
        .send(RouteMessage::Done {
            job_id,
            result: Ok(Value::Null),
        })
        .unwrap();
    let report = work.wait_player(&session, job_id, None).unwrap();
    assert_eq!(report.report.result, BuildResultKind::Succeeded);
    assert_eq!(work.player_builds.len(), 1);
    assert_eq!(work.player_builds[0].0, Some(older));
    assert!(!work.is_building());
}

#[test]
fn a_player_build_that_cannot_start_still_reports_a_failure() {
    crate::initialize_editor_registry();
    // No project is open, so the platform build is not enabled.
    let mut session = EditorSession::new();
    let mut work = BuildService::new();

    let start = work.start_platform(&mut session, web_build(), false, None);

    assert!(!start.result.is_success());
    assert!(!start.worker_started);
    assert_eq!(
        work.player_builds,
        [(
            None,
            PlayerBuildReport::without_worker(
                web_build(),
                BuildResultKind::Failed,
                Duration::ZERO,
                vec![start.result.message.clone()],
            )
        )]
    );
}

#[test]
fn a_worker_waits_for_the_run_it_works_for_and_takes_only_the_first() {
    crate::initialize_editor_registry();
    let (run_tx, run_rx) = std::sync::mpsc::channel();
    let cancel = BuildCancelHandle::new();
    let mut work = BuildService::new();
    let job_id = EditorJobId::from_u64(3);
    work.active = Some(ActiveBuild {
        job_id,
        kind: BuildKind::Route,
        roles: BuildRoles::default(),
        cancel: cancel.clone(),
        worker: None,
        route: Some(ActiveRoute {
            spec: route_spec(api::PROJECT_CHECK).unwrap(),
            run: Some(run_tx),
        }),
    });

    work.hand_over_run(EditorJobId::from_u64(4), "other:1");
    assert!(run_rx.try_recv().is_err(), "another job's run is not this worker's");
    work.hand_over_run(job_id, "session:7");
    work.hand_over_run(job_id, "session:8");
    assert_eq!(
        route_runner::await_run(&run_rx, &cancel),
        Ok(JobId::from_text("session:7"))
    );
    assert_eq!(
        route_runner::await_run(&run_rx, &cancel),
        Err(RouteWorkerError::Cancelled),
        "a worker without a run has nothing to work for"
    );

    let (_run_tx, run_rx) = std::sync::mpsc::channel();
    cancel.cancel();
    assert_eq!(
        route_runner::await_run(&run_rx, &cancel),
        Err(RouteWorkerError::Cancelled)
    );
}

#[test]
fn a_route_ends_its_job_with_what_the_worker_made() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    let mut state = acacia_editor::state::EditorState::default();
    state.set_project("Routes", project.path().display().to_string(), "Loaded");
    let session = std::cell::RefCell::new(EditorSession::from_state(state));
    let spec = route_spec(api::PROJECT_CHECK).unwrap();
    let endings = [
        (
            Ok(json!({"errors":0})),
            EditorJobStatus::Succeeded,
            "Completed Acacia.Project.Check.",
            Some(json!({"errors":0})),
        ),
        (
            Err(RouteWorkerError::RouteFailed {
                message: "Found 2 errors.".into(),
                value: Some(json!({"errors":2})),
            }),
            EditorJobStatus::Failed,
            "Found 2 errors.",
            Some(json!({"errors":2})),
        ),
        (Err(failed("no manifest")), EditorJobStatus::Failed, "no manifest", None),
    ];

    for (ended, status, message, made) in endings {
        let mut work = BuildService::new();
        work.set_route_runner(fixture_runner(move |worker, _, _, output| {
            assert_eq!(worker.arguments, json!({"strict":true}));
            output(format!("checked with {}", worker.api));
            ended.clone()
        }));
        let start = work.start_route(&mut session.borrow_mut(), spec, json!({"strict":true}), None);
        let job_id = start.job_id.unwrap();
        assert!(start.worker_started);
        assert_eq!(start.result.message, "Running Acacia.Project.Check.");
        let busy = work.start_route(&mut session.borrow_mut(), spec, json!({}), None);
        assert!(!busy.result.is_success());
        assert_eq!(busy.result.message, "A build is already running.");
        assert!(busy.job_id.is_none(), "a refused route has no job");

        work.wait_route(&session, job_id, None).unwrap();
        assert!(!work.is_building());
        assert!(work.player_builds.is_empty(), "only a player build has a report");
        let job = session.borrow().job(job_id).unwrap();
        assert_eq!((job.status, job.message.as_str()), (status, message));
        assert_eq!(job.result, made);
        let console = session.borrow().snapshot().console_entries;
        assert!(
            console
                .iter()
                .any(|entry| entry.message == "checked with Acacia.Project.Check" && entry.source == "project")
        );
    }
}

#[path = "builds/both_roles.rs"]
mod both_roles;
#[cfg(unix)]
#[path = "builds/declaration_reload.rs"]
mod declaration_reload;

#[test]
fn script_worker_shows_each_stage_as_its_jobs_progress_and_preserves_the_complete_outcome() {
    crate::initialize_editor_registry();
    struct Builder {
        project_dir: std::path::PathBuf,
        outcome: BuildOutcome,
    }
    impl ScriptBuilder for Builder {
        fn run(
            &self,
            params: &project::BuildScriptsParams,
            cancel: &BuildCancelHandle,
            native_changed: bool,
            on_progress: &mut dyn FnMut(ScriptBuildProgress<'_>),
        ) -> Result<BuildOutcome, project::EditorProjectError> {
            assert_eq!(params.project_dir, self.project_dir);
            assert!(!cancel.is_cancelled());
            assert!(native_changed);
            on_progress(ScriptBuildProgress::Stage("Building the engine."));
            on_progress(ScriptBuildProgress::Stage("Compiling scripts."));
            Ok(self.outcome.clone())
        }
    }

    let directory = tempfile::tempdir().unwrap();
    let expected = BuildOutcome {
        output_dir: directory.path().join("script output"),
        editor_metadata: Some(acacia_editor::project::EditorScriptMetadata {
            behaviors: Vec::new(),
            reference_metadata: acacia_editor::state::SerializedReferenceEditorMetadata::from_field_map(
                &Default::default(),
            ),
            descriptor_warning: Some("Missing field descriptors".into()),
            descriptor_level: Some(acacia_editor::state::ConsoleLevel::Warn),
        }),
        info_message: "Built project scripts".into(),
        script_assembly_path: Some(directory.path().join("script output/GameAssembly.dll")),
    };
    let mut session = EditorSession::new();
    let job_id = session.enqueue_job(EditorJobKind::BuildScripts, "Build Scripts");
    session.start_job(job_id);
    let mut work = BuildService::new();
    work.native_script_build = true;
    work.active = Some(ActiveBuild {
        job_id,
        kind: BuildKind::Scripts,
        roles: BuildRoles::CLIENT,
        cancel: BuildCancelHandle::new(),
        worker: None,
        route: None,
    });
    let worker = spawn_build_scripts_thread(
        work.script_tx.clone(),
        job_id,
        vec![BuildScriptsParams {
            project_dir: directory.path().to_owned(),
            role: RuntimeRole::Client,
        }],
        BuildCancelHandle::new(),
        std::sync::Arc::new(Builder {
            project_dir: directory.path().to_owned(),
            outcome: expected.clone(),
        }),
        true,
    );
    worker.join().unwrap();
    let mut update = BuildCompletions::default();
    work.drain_scripts(&mut session, &mut update);
    let [
        BuildEvent::ScriptsBuilt {
            job_id: delivered_job,
            built,
            failure: None,
            native_changed,
        },
    ] = update.events.as_slice()
    else {
        panic!("the successful worker must deliver exactly one script outcome");
    };
    assert_eq!(*delivered_job, job_id);
    assert_eq!(built.client.as_ref(), Some(&expected));
    assert_eq!(built.server, None);
    assert!(*native_changed);
    assert!(!work.is_building());
    let job = session.jobs().into_iter().find(|job| job.id == job_id).unwrap();
    assert_eq!(job.status, EditorJobStatus::Running);
    assert_eq!(
        job.message, "Compiling scripts.",
        "the last stage is not the job's progress"
    );
    assert!(update.refresh_hints.contains(&EditorRefreshHint::Jobs));
    println!(
        "completion layout: path={} outcome={} message={}",
        std::mem::size_of::<std::path::PathBuf>(),
        std::mem::size_of::<BuildOutcome>(),
        std::mem::size_of::<BuildScriptsCompletion>(),
    );
}

/// A warning the build met is a console warning of its own, also when the
/// build then fails, and a build the service no longer owns shows none.
#[test]
fn a_script_builds_warning_is_its_own_console_line_when_the_build_fails() {
    crate::initialize_editor_registry();
    const WARNING: &str = "NuGet.Config is the project's own NuGet configuration.";
    struct Builder;
    impl ScriptBuilder for Builder {
        fn run(
            &self,
            _: &project::BuildScriptsParams,
            _: &BuildCancelHandle,
            _: bool,
            on_progress: &mut dyn FnMut(ScriptBuildProgress<'_>),
        ) -> Result<BuildOutcome, project::EditorProjectError> {
            on_progress(ScriptBuildProgress::Warning(WARNING));
            Err(project::EditorProjectError::DotnetBuildFailed("CS1002".into()))
        }
    }
    let warnings = |session: &EditorSession| {
        let console = session.snapshot().console_entries;
        console
            .iter()
            .filter(|entry| entry.level == acacia_editor::state::ConsoleLevel::Warn)
            .map(|entry| (entry.message.clone(), entry.source.clone()))
            .collect::<Vec<_>>()
    };
    let build = |session: &mut EditorSession, work: &mut BuildService, owned: bool| {
        let job_id = session.enqueue_job(EditorJobKind::BuildScripts, "Build Scripts");
        session.start_job(job_id);
        work.active = owned.then(|| ActiveBuild {
            job_id,
            kind: BuildKind::Scripts,
            roles: BuildRoles::CLIENT,
            cancel: BuildCancelHandle::new(),
            worker: None,
            route: None,
        });
        let params = BuildScriptsParams {
            project_dir: std::path::PathBuf::from("/tmp/warned"),
            role: RuntimeRole::Client,
        };
        let worker = spawn_build_scripts_thread(
            work.script_tx.clone(),
            job_id,
            vec![params],
            BuildCancelHandle::new(),
            std::sync::Arc::new(Builder),
            false,
        );
        worker.join().unwrap();
        let mut update = BuildCompletions::default();
        work.drain_scripts(session, &mut update);
        (job_id, update)
    };
    let mut session = EditorSession::new();
    let mut work = BuildService::new();

    let (job_id, update) = build(&mut session, &mut work, true);
    assert_eq!(warnings(&session), [(WARNING.to_owned(), "scripting".to_owned())]);
    assert_eq!(job_status(&session, job_id), Some(EditorJobStatus::Failed));
    assert!(update.refresh_hints.contains(&EditorRefreshHint::Console));
    assert!(
        session
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| entry.level == acacia_editor::state::ConsoleLevel::Error && entry.message.contains("CS1002"))
    );

    build(&mut session, &mut work, false);
    assert_eq!(warnings(&session).len(), 1, "a build the service does not own warned");
}
