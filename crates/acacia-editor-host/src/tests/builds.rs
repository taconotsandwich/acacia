use super::*;

#[test]
fn finishing_only_releases_the_matching_build() {
    let first = EditorJobId::from_u64(7);
    let other = EditorJobId::from_u64(8);
    let mut work = BuildService::new();
    work.active = Some(ActiveBuild {
        job_id: first,
        kind: BuildKind::Scripts,
        cancel: BuildCancelHandle::new(),
        worker: None,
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
        cancel: BuildCancelHandle::new(),
        worker: None,
    });

    work.follow_up = Some((job_id, BuildFollowUp::ScriptsThenPlay));
    assert!(work.cancel_job(&mut session, job_id));
    assert!(work.follow_up.is_none());
    assert!(work.is_building());
    work.native_plugin_tx
        .send(NativePluginBuildCompletion::Success { job_id, plugins: 1 })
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
        cancel: BuildCancelHandle::new(),
        worker: None,
    });
    work.native_plugin_tx
        .send(NativePluginBuildCompletion::Success {
            job_id: stale,
            plugins: 1,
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
        kind: BuildKind::Platform,
        cancel: BuildCancelHandle::new(),
        worker: None,
    });

    assert_eq!(work.request_cancel(job_id), Some(BuildKind::Platform));
    assert!(work.owns(job_id, BuildKind::Platform));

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
        kind: BuildKind::Platform,
        cancel,
        worker: Some(worker),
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
    build.output_path = Some(profile.output_path.clone().into());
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

/// A player build of the web target whose worker is running.
fn running_player_build(session: &mut EditorSession, work: &mut BuildService) -> EditorJobId {
    let job_id = session.enqueue_job(EditorJobKind::Custom("PlatformBuild".into()), "Build Web (dev)");
    session.start_job(job_id);
    work.active = Some(ActiveBuild {
        job_id,
        kind: BuildKind::Platform,
        cancel: BuildCancelHandle::new(),
        worker: None,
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
    let tx = work.platform_tx.clone();
    work.active.as_mut().unwrap().worker = Some(std::thread::spawn(move || {
        while !cancel.is_cancelled() {
            std::thread::yield_now();
        }
        tx.send(PlatformBuildMessage::Done {
            job_id,
            result: Err(project::PlatformBuildError::Cancelled),
        })
        .unwrap();
    }));

    work.shutdown();

    assert!(!work.is_building());
    let reports = work.take_player_builds();
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].build, web_build());
    assert_eq!(reports[0].result, BuildResultKind::Cancelled);
    work.shutdown();
    assert!(work.player_builds.is_empty());
}

#[test]
fn an_ended_player_build_reports_how_it_ended() {
    crate::initialize_editor_registry();
    let mut session = EditorSession::new();
    let mut work = BuildService::new();
    let failed = project::PlatformBuildError::NonZeroExit { code: Some(2) };
    let failure = failed.to_string();
    let endings = [
        (
            Ok(project::PlatformBuildSummary {
                label: "Build Web (dev)".into(),
            }),
            BuildResultKind::Succeeded,
            Vec::new(),
        ),
        (Err(failed), BuildResultKind::Failed, vec![failure]),
        (
            Err(project::PlatformBuildError::Cancelled),
            BuildResultKind::Cancelled,
            Vec::new(),
        ),
    ];

    for (result, ended, errors) in endings {
        let job_id = running_player_build(&mut session, &mut work);
        work.platform_tx
            .send(PlatformBuildMessage::Done { job_id, result })
            .unwrap();
        work.poll_completions(&mut session);

        let reports = std::mem::take(&mut work.player_builds);
        let [(id, report)] = reports.as_slice() else {
            panic!("one report per ended build, not {reports:?}");
        };
        assert_eq!(*id, Some(job_id));
        assert_eq!(
            (&report.build, report.result, &report.errors),
            (&web_build(), ended, &errors)
        );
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
        PlayerBuildReport {
            build: web_build(),
            result: BuildResultKind::Failed,
            duration: Duration::ZERO,
            errors: vec!["older".into()],
        },
    ));
    let job_id = running_player_build(&mut session.borrow_mut(), &mut work);
    work.platform_tx
        .send(PlatformBuildMessage::Done {
            job_id,
            result: Ok(project::PlatformBuildSummary { label: "Done".into() }),
        })
        .unwrap();
    let report = work.wait_platform(&session, job_id, None).unwrap();
    assert_eq!(report.result, BuildResultKind::Succeeded);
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
            PlayerBuildReport {
                build: web_build(),
                result: BuildResultKind::Failed,
                duration: Duration::ZERO,
                errors: vec![start.result.message.clone()],
            }
        )]
    );
}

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
            on_stage: &mut dyn FnMut(&str),
        ) -> Result<BuildOutcome, project::EditorProjectError> {
            assert_eq!(params.project_dir, self.project_dir);
            assert!(!cancel.is_cancelled());
            assert!(native_changed);
            on_stage("Building the engine.");
            on_stage("Compiling scripts.");
            Ok(self.outcome.clone())
        }
    }

    let directory = tempfile::tempdir().unwrap();
    let expected = BuildOutcome {
        output_dir: directory.path().join("script output"),
        behaviors: Vec::new(),
        reference_metadata: acacia_editor::state::SerializedReferenceEditorMetadata::from_field_map(&Default::default()),
        info_message: "Built project scripts".into(),
        descriptor_warning: Some("Missing field descriptors".into()),
        descriptor_level: Some(acacia_editor::state::ConsoleLevel::Warn),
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
        cancel: BuildCancelHandle::new(),
        worker: None,
    });
    let worker = spawn_build_scripts_thread(
        work.script_tx.clone(),
        job_id,
        project::BuildScriptsParams {
            project_dir: directory.path().to_owned(),
        },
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
            outcome,
            native_changed,
        },
    ] = update.events.as_slice()
    else {
        panic!("the successful worker must deliver exactly one script outcome");
    };
    assert_eq!(*delivered_job, job_id);
    assert_eq!(outcome, &expected);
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
