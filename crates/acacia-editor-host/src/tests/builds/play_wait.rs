use super::*;

#[test]
fn reuse_requires_a_build_that_covers_the_pending_play_work() {
    crate::initialize_editor_registry();
    for (kind, native_scripts, scripts, native_plugins, expected) in [
        (
            BuildKind::Scripts,
            false,
            true,
            false,
            Some(BuildFollowUp::Play),
        ),
        (
            BuildKind::Scripts,
            true,
            true,
            true,
            Some(BuildFollowUp::Play),
        ),
        (
            BuildKind::Scripts,
            false,
            false,
            false,
            Some(BuildFollowUp::Play),
        ),
        (BuildKind::Scripts, false, true, true, None),
        (BuildKind::Platform, false, true, false, None),
        (BuildKind::NativePlugins, false, true, false, None),
        (
            BuildKind::NativePlugins,
            false,
            true,
            true,
            Some(BuildFollowUp::ScriptsThenPlay),
        ),
        (
            BuildKind::NativePlugins,
            false,
            false,
            true,
            Some(BuildFollowUp::Play),
        ),
    ] {
        let mut session = EditorSession::new();
        let job_id = session.enqueue_job(EditorJobKind::BuildScripts, "Existing build");
        session.start_job(job_id);
        let mut service = BuildService::new();
        service.active = Some(ActiveBuild {
            job_id,
            kind,
            cancel: BuildCancelHandle::new(),
            worker: None,
        });
        service.native_script_build = native_scripts;
        let reused = service.reuse_for_play(
            &session,
            PendingPlayBuilds {
                scripts,
                native_plugins,
            },
        );
        assert_eq!(reused.is_some(), expected.is_some(), "{kind:?}");
        if let Some(reused) = reused {
            assert_eq!(reused.job_id, Some(job_id));
            assert!(reused.result.is_success());
            assert!(!reused.worker_started);
        }
        assert_eq!(service.follow_up, expected.map(|next| (job_id, next)));
        assert_eq!(session.jobs().len(), 1);
        service.request_cancel(job_id);
        assert!(
            service
                .reuse_for_play(
                    &session,
                    PendingPlayBuilds {
                        scripts,
                        native_plugins
                    }
                )
                .is_none()
        );
    }
}

#[test]
fn reusing_a_plugin_build_preserves_its_script_follow_up() {
    crate::initialize_editor_registry();
    let mut session = EditorSession::new();
    let job_id = session.enqueue_job(EditorJobKind::BuildNativePlugins, "Build Plugins");
    session.start_job(job_id);
    let mut service = BuildService::new();
    service.active = Some(ActiveBuild {
        job_id,
        kind: BuildKind::NativePlugins,
        cancel: BuildCancelHandle::new(),
        worker: None,
    });
    service.follow_up = Some((job_id, BuildFollowUp::Scripts));
    assert!(
        service
            .reuse_for_play(
                &session,
                PendingPlayBuilds {
                    scripts: false,
                    native_plugins: true
                }
            )
            .is_some()
    );
    assert_eq!(
        service.follow_up,
        Some((job_id, BuildFollowUp::ScriptsThenPlay))
    );
}

#[test]
fn a_reused_plugin_build_failure_names_the_build_in_one_error() {
    crate::initialize_editor_registry();
    let mut session = EditorSession::new();
    let job_id = session.enqueue_job(EditorJobKind::BuildNativePlugins, "Build Plugins");
    session.start_job(job_id);
    let mut service = BuildService::new();
    service.active = Some(ActiveBuild {
        job_id,
        kind: BuildKind::NativePlugins,
        cancel: BuildCancelHandle::new(),
        worker: None,
    });
    service
        .reuse_for_play(
            &session,
            PendingPlayBuilds {
                scripts: false,
                native_plugins: true,
            },
        )
        .unwrap();
    service
        .native_plugin_tx
        .send(NativePluginBuildCompletion::Failure {
            job_id,
            error: "fixture compile error".into(),
        })
        .unwrap();
    let update = service.poll(&mut session);
    assert!(update.play_build_failed);
    assert!(!update.enter_play);
    assert!(!service.poll(&mut session).play_build_failed);
    let errors: Vec<_> = session
        .snapshot()
        .console_entries
        .into_iter()
        .filter(|entry| entry.level == acacia_editor::state::ConsoleLevel::Error)
        .collect();
    assert_eq!(errors.len(), 1);
    assert_eq!(
        errors[0].message,
        "Build Plugins failed: fixture compile error"
    );
}
