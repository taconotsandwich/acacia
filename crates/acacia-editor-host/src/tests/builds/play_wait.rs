use super::*;

const NONE: BuildRoles = BuildRoles {
    client: false,
    server: false,
};
const CLIENT: BuildRoles = BuildRoles::CLIENT;
const SERVER: BuildRoles = BuildRoles::SERVER;
const BOTH: BuildRoles = BuildRoles::BOTH;

/// What Play waits for when it asks for `scripts` and `native_plugins` while a
/// build of `kind` runs for `roles`. A build it cannot use, or one already
/// cancelled, is not waited for.
fn follow_up(
    (kind, roles, native_scripts): (BuildKind, BuildRoles, bool),
    scripts: BuildRoles,
    native_plugins: BuildRoles,
) -> Option<BuildFollowUp> {
    let mut session = EditorSession::new();
    let job_id = session.enqueue_job(EditorJobKind::BuildScripts, "Existing build");
    session.start_job(job_id);
    let mut service = BuildService::new();
    service.active = Some(ActiveBuild {
        job_id,
        kind,
        roles,
        cancel: BuildCancelHandle::new(),
        worker: None,
        route: None,
    });
    service.native_script_build = native_scripts;
    let pending = PendingPlayBuilds {
        scripts,
        native_plugins,
    };
    let reused = service.reuse_for_play(&session, pending);
    let follow_up = service.follow_up;
    assert_eq!(reused.is_some(), follow_up.is_some(), "{kind:?}");
    if let Some(reused) = reused {
        assert_eq!(reused.job_id, Some(job_id));
        assert!(reused.result.is_success());
        assert!(!reused.worker_started);
    }
    assert_eq!(session.jobs().len(), 1);
    service.request_cancel(job_id);
    assert!(service.reuse_for_play(&session, pending).is_none());
    follow_up.map(|(id, next)| {
        assert_eq!(id, job_id);
        next
    })
}

#[test]
fn reuse_requires_a_build_that_covers_the_pending_play_work() {
    crate::initialize_editor_registry();
    let scripts = (BuildKind::Scripts, CLIENT, false);
    let native_scripts = (BuildKind::Scripts, CLIENT, true);
    let plugins = (BuildKind::NativePlugins, CLIENT, false);
    for (running, pending_scripts, pending_plugins, expected) in [
        (scripts, CLIENT, NONE, Some(BuildFollowUp::Play)),
        (native_scripts, CLIENT, CLIENT, Some(BuildFollowUp::Play)),
        (scripts, NONE, NONE, Some(BuildFollowUp::Play)),
        (scripts, CLIENT, CLIENT, None),
        ((BuildKind::Route, NONE, false), CLIENT, NONE, None),
        (plugins, CLIENT, NONE, None),
        (plugins, CLIENT, CLIENT, Some(BuildFollowUp::ScriptsThenPlay(CLIENT))),
        (plugins, NONE, CLIENT, Some(BuildFollowUp::Play)),
    ] {
        assert_eq!(
            follow_up(running, pending_scripts, pending_plugins),
            expected,
            "{running:?}"
        );
    }
}

#[test]
fn reuse_builds_the_roles_the_running_build_leaves_out() {
    crate::initialize_editor_registry();
    let scripts = |roles| (BuildKind::Scripts, roles, false);
    let native_scripts = |roles| (BuildKind::Scripts, roles, true);
    let plugins = |roles| (BuildKind::NativePlugins, roles, false);
    for (running, pending_scripts, pending_plugins, expected) in [
        (scripts(BOTH), BOTH, NONE, Some(BuildFollowUp::Play)),
        (scripts(BOTH), SERVER, NONE, Some(BuildFollowUp::Play)),
        (
            scripts(CLIENT),
            BOTH,
            NONE,
            Some(BuildFollowUp::ScriptsThenPlay(SERVER)),
        ),
        (
            scripts(SERVER),
            BOTH,
            NONE,
            Some(BuildFollowUp::ScriptsThenPlay(CLIENT)),
        ),
        (
            scripts(SERVER),
            CLIENT,
            NONE,
            Some(BuildFollowUp::ScriptsThenPlay(CLIENT)),
        ),
        (native_scripts(BOTH), BOTH, CLIENT, Some(BuildFollowUp::Play)),
        (native_scripts(BOTH), BOTH, BOTH, None),
        (native_scripts(BOTH), NONE, SERVER, None),
        (plugins(CLIENT), NONE, BOTH, None),
        (plugins(SERVER), NONE, CLIENT, None),
        (plugins(BOTH), NONE, SERVER, Some(BuildFollowUp::Play)),
        (plugins(BOTH), BOTH, BOTH, Some(BuildFollowUp::ScriptsThenPlay(BOTH))),
        (
            plugins(BOTH),
            SERVER,
            BOTH,
            Some(BuildFollowUp::ScriptsThenPlay(SERVER)),
        ),
    ] {
        assert_eq!(
            follow_up(running, pending_scripts, pending_plugins),
            expected,
            "{running:?} for {pending_scripts:?} and {pending_plugins:?}"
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
        roles: BuildRoles::CLIENT,
        cancel: BuildCancelHandle::new(),
        worker: None,
        route: None,
    });
    for (planned, scripts, expected) in [
        (BuildFollowUp::Scripts(CLIENT), NONE, CLIENT),
        (BuildFollowUp::Scripts(CLIENT), SERVER, BOTH),
        (BuildFollowUp::ScriptsThenPlay(SERVER), NONE, SERVER),
    ] {
        service.follow_up = Some((job_id, planned));
        let pending = PendingPlayBuilds {
            scripts,
            native_plugins: CLIENT,
        };
        assert!(service.reuse_for_play(&session, pending).is_some());
        assert_eq!(
            service.follow_up,
            Some((job_id, BuildFollowUp::ScriptsThenPlay(expected)))
        );
    }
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
        roles: BuildRoles::CLIENT,
        cancel: BuildCancelHandle::new(),
        worker: None,
        route: None,
    });
    service
        .reuse_for_play(
            &session,
            PendingPlayBuilds {
                scripts: NONE,
                native_plugins: CLIENT,
            },
        )
        .unwrap();
    service
        .native_plugin_tx
        .send(NativePluginBuildCompletion {
            job_id,
            client_built: false,
            result: Err(NativePluginBuildFailure::Message("fixture compile error".into())),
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
    assert_eq!(errors[0].message, "Build Plugins failed: fixture compile error");
}
