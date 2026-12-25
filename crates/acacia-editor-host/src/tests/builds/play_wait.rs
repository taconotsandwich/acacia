use super::*;

const NONE: BuildRoles = BuildRoles {
    client: false,
    server: false,
};
const CLIENT: BuildRoles = BuildRoles::CLIENT;
const SERVER: BuildRoles = BuildRoles::SERVER;
const BOTH: BuildRoles = BuildRoles::BOTH;

type Running = (BuildKind, BuildRoles, bool);

fn builds(scripts: BuildRoles, native_plugins: BuildRoles) -> PendingPlayBuilds {
    PendingPlayBuilds {
        scripts,
        native_plugins,
    }
}

fn scripts(roles: BuildRoles) -> Running {
    (BuildKind::Scripts, roles, false)
}

/// A script build that builds the Rust scripts too.
fn native_scripts(roles: BuildRoles) -> Running {
    (BuildKind::Scripts, roles, true)
}

fn plugins(roles: BuildRoles) -> Running {
    (BuildKind::NativePlugins, roles, false)
}

const ROUTE: Running = (BuildKind::Route, NONE, false);

/// What follows the build of `kind` that runs for `roles` once Play, which
/// needs `pending`, waits for it. `None` when Play does not wait. One already
/// cancelled is never waited for.
fn follow_up(
    (kind, roles, native_scripts): Running,
    pending: PendingPlayBuilds,
    decided: bool,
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
    let reused = service.reuse_for_play(&session, pending, decided);
    let follow_up = service.follow_up;
    assert_eq!(reused.is_some(), follow_up.is_some(), "{kind:?}");
    if let Some(reused) = reused {
        assert_eq!(reused.job_id, Some(job_id));
        assert!(reused.result.is_success());
        assert!(!reused.worker_started);
    }
    assert_eq!(session.jobs().len(), 1);
    service.request_cancel(job_id);
    assert!(service.reuse_for_play(&session, pending, decided).is_none());
    follow_up.map(|(id, next)| {
        assert_eq!(id, job_id);
        next
    })
}

#[test]
fn play_waits_for_the_running_build_and_then_builds_what_it_leaves_out() {
    use BuildFollowUp::{Play, ScriptsThenPlay};
    crate::initialize_editor_registry();
    let plugins_then_play = |scripts, plugins| BuildFollowUp::PluginsThenPlay(builds(scripts, plugins));
    for (running, pending, expected) in [
        (scripts(CLIENT), builds(NONE, NONE), Play),
        (scripts(CLIENT), builds(CLIENT, NONE), Play),
        (scripts(CLIENT), builds(BOTH, NONE), ScriptsThenPlay(SERVER)),
        (scripts(CLIENT), builds(CLIENT, CLIENT), plugins_then_play(NONE, CLIENT)),
        (
            scripts(CLIENT),
            builds(SERVER, CLIENT),
            plugins_then_play(SERVER, CLIENT),
        ),
        (scripts(SERVER), builds(CLIENT, NONE), ScriptsThenPlay(CLIENT)),
        (scripts(SERVER), builds(BOTH, NONE), ScriptsThenPlay(CLIENT)),
        (scripts(BOTH), builds(SERVER, NONE), Play),
        (scripts(BOTH), builds(BOTH, NONE), Play),
        (native_scripts(CLIENT), builds(CLIENT, CLIENT), Play),
        (
            native_scripts(CLIENT),
            builds(NONE, SERVER),
            plugins_then_play(NONE, SERVER),
        ),
        (native_scripts(BOTH), builds(BOTH, BOTH), Play),
        (native_scripts(BOTH), builds(NONE, SERVER), Play),
        (plugins(CLIENT), builds(NONE, CLIENT), Play),
        (plugins(CLIENT), builds(CLIENT, NONE), ScriptsThenPlay(CLIENT)),
        (plugins(CLIENT), builds(CLIENT, CLIENT), ScriptsThenPlay(CLIENT)),
        (plugins(CLIENT), builds(NONE, BOTH), plugins_then_play(NONE, SERVER)),
        (plugins(SERVER), builds(NONE, CLIENT), plugins_then_play(NONE, CLIENT)),
        (plugins(BOTH), builds(NONE, SERVER), Play),
        (plugins(BOTH), builds(BOTH, BOTH), ScriptsThenPlay(BOTH)),
        (plugins(BOTH), builds(SERVER, BOTH), ScriptsThenPlay(SERVER)),
        (ROUTE, builds(CLIENT, NONE), ScriptsThenPlay(CLIENT)),
        (ROUTE, builds(BOTH, SERVER), plugins_then_play(BOTH, SERVER)),
    ] {
        assert_eq!(
            follow_up(running, pending, true),
            Some(expected),
            "{running:?} for {pending:?}"
        );
    }
}

#[test]
fn play_that_needs_no_build_starts_beside_one_that_leaves_the_scripts_alone() {
    crate::initialize_editor_registry();
    for decided in [false, true] {
        for running in [plugins(BOTH), ROUTE] {
            assert_eq!(follow_up(running, builds(NONE, NONE), decided), None, "{running:?}");
        }
        for running in [scripts(CLIENT), scripts(SERVER), native_scripts(BOTH)] {
            let expected = Some(BuildFollowUp::Play);
            assert_eq!(follow_up(running, builds(NONE, NONE), decided), expected, "{running:?}");
        }
    }
}

#[test]
fn a_build_that_makes_nothing_play_lacks_is_waited_for_only_once_that_is_decided() {
    crate::initialize_editor_registry();
    for (running, pending, waits) in [
        (scripts(CLIENT), builds(SERVER, NONE), false),
        (scripts(CLIENT), builds(SERVER, CLIENT), false),
        (scripts(CLIENT), builds(BOTH, NONE), true),
        (scripts(CLIENT), builds(CLIENT, CLIENT), true),
        (native_scripts(CLIENT), builds(NONE, CLIENT), true),
        (native_scripts(CLIENT), builds(SERVER, SERVER), false),
        (plugins(CLIENT), builds(CLIENT, NONE), false),
        (plugins(CLIENT), builds(NONE, SERVER), false),
        (plugins(CLIENT), builds(CLIENT, CLIENT), true),
        (ROUTE, builds(CLIENT, NONE), false),
        (ROUTE, builds(BOTH, BOTH), false),
    ] {
        let decided = follow_up(running, pending, true);
        assert!(decided.is_some(), "{running:?} for {pending:?}");
        assert_eq!(
            follow_up(running, pending, false),
            decided.filter(|_| waits),
            "{running:?} for {pending:?}"
        );
    }
}

#[test]
fn waiting_for_a_build_keeps_the_builds_already_planned_after_it() {
    use BuildFollowUp::{PluginsThenPlay, Scripts, ScriptsThenPlay};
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
    for (planned, pending, expected) in [
        (Scripts(CLIENT), builds(NONE, CLIENT), ScriptsThenPlay(CLIENT)),
        (Scripts(CLIENT), builds(SERVER, CLIENT), ScriptsThenPlay(BOTH)),
        (ScriptsThenPlay(SERVER), builds(NONE, CLIENT), ScriptsThenPlay(SERVER)),
        (
            Scripts(CLIENT),
            builds(NONE, SERVER),
            PluginsThenPlay(builds(CLIENT, SERVER)),
        ),
        (
            PluginsThenPlay(builds(CLIENT, SERVER)),
            builds(SERVER, CLIENT),
            PluginsThenPlay(builds(BOTH, SERVER)),
        ),
    ] {
        service.follow_up = Some((job_id, planned));
        assert!(service.reuse_for_play(&session, pending, true).is_some());
        assert_eq!(service.follow_up, Some((job_id, expected)), "{planned:?}");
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
    service.reuse_for_play(&session, builds(NONE, CLIENT), true).unwrap();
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
        .iter()
        .filter(|entry| entry.level == acacia_editor::state::ConsoleLevel::Error)
        .cloned()
        .collect();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].message, "Build Plugins failed: fixture compile error");
}
