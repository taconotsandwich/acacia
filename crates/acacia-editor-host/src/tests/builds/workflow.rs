use super::*;
use crate::render_coordinator::RenderCoordinator;
use acacia_editor::project::BuildOutcome;

fn render() -> RenderCoordinator {
    use crate::render_coordinator::VisibleRenderers;
    use crate::test_support::world_view::TestWorldView;
    crate::initialize_editor_registry();
    RenderCoordinator::new(
        Some(VisibleRenderers {
            viewport: Box::new(TestWorldView::new(1, 1)),
            asset_preview: Box::new(TestWorldView::new(1, 1)),
            game_view: Box::new(TestWorldView::new(1, 1)),
        }),
        0,
    )
}

#[test]
fn successful_script_completion_reports_warning_and_play_once_but_cancelled_completion_does_neither() {
    crate::initialize_editor_registry();
    for cancelled in [false, true] {
        let session = RefCell::new(EditorSession::new());
        let job_id = session
            .borrow_mut()
            .enqueue_job(EditorJobKind::BuildScripts, "Build Scripts");
        session.borrow_mut().start_job(job_id);
        let mut service = BuildService::new();
        service.active = Some(ActiveBuild {
            job_id,
            kind: BuildKind::Scripts,
            roles: BuildRoles::CLIENT,
            cancel: BuildCancelHandle::new(),
            worker: None,
            route: None,
        });
        service.follow_up = Some((job_id, BuildFollowUp::Play));
        if cancelled {
            assert!(service.cancel_job(&mut session.borrow_mut(), job_id));
        }
        service
            .script_tx
            .send(BuildScriptsMessage::Done(Box::new(BuildScriptsCompletion {
                job_id,
                built: client_scripts(Some("Missing field descriptors")),
                failure: None,
            })))
            .unwrap();
        let mut update = service.poll(&mut session.borrow_mut());
        update.complete_script_builds(&session, || panic!("no Play session is active"));
        service.continue_pending_builds(&mut session.borrow_mut(), &mut update);
        assert_eq!(update.enter_play, !cancelled);
        assert_eq!(update.extension_reload.is_some(), !cancelled);
        assert!(update.declarations.is_none());
        assert_eq!(
            update.warnings,
            if cancelled {
                Vec::<String>::new()
            } else {
                vec!["Missing field descriptors".into()]
            }
        );
        assert_eq!(
            job_status(&session.borrow(), job_id),
            Some(if cancelled {
                EditorJobStatus::Cancelled
            } else {
                EditorJobStatus::Succeeded
            })
        );
        assert!(!service.is_building());
        let next = service.poll(&mut session.borrow_mut());
        assert!(!next.enter_play);
        assert!(next.extension_reload.is_none());
        assert!(next.warnings.is_empty());
    }
}

#[test]
fn follow_up_is_consumed_only_by_its_build_completion() {
    let mut service = BuildService::new();
    let plugins = EditorJobId::from_u64(11);
    let scripts = EditorJobId::from_u64(12);
    service.follow_up = Some((plugins, BuildFollowUp::ScriptsThenPlay(BuildRoles::CLIENT)));
    assert_eq!(service.take_follow_up(scripts), BuildFollowUp::None);
    assert_eq!(
        service.take_follow_up(plugins),
        BuildFollowUp::ScriptsThenPlay(BuildRoles::CLIENT)
    );
    assert_eq!(service.take_follow_up(plugins), BuildFollowUp::None);
}

#[test]
fn a_successful_empty_script_build_completes_the_requested_play_chain() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        r#"[project]
name = "workflow"
[engine]
version = "0.1.0"
[engine.packages]
enabled = []
"#,
    )
    .unwrap();
    let (mut session, _) = EditorSession::open_project(project.path(), None).unwrap();
    let mut service = BuildService::new();
    let mut update = BuildUpdate::default();
    service.continue_build(
        &mut session,
        BuildFollowUp::ScriptsThenPlay(BuildRoles::CLIENT),
        &mut update,
    );
    assert!(update.enter_play);
    assert!(!service.is_building());
    assert!(service.follow_up.is_none());
    assert!(session.jobs().is_empty());
}
#[test]
fn script_rebuild_runs_stop_hooks_before_the_old_editor_code_disconnects() {
    use crate::editor_events::EditorEvents;
    use crate::play_presentation::PlayPresentation;
    use crate::test_support::editor_events::Recorder;
    use acacia_editor::dock::controller::DockState;
    use acacia_editor::session::ScriptChangePolicy;
    use acacia_editor::test_play_backend::{Backend, session};
    use std::{cell::RefCell, rc::Rc};

    let session = Rc::new(RefCell::new(session(Backend::default())));
    session
        .borrow_mut()
        .set_script_change_policy(ScriptChangePolicy::StopPlayAndReload);
    let render = render();
    let events = Rc::new(EditorEvents::default());
    let code = Recorder::new(&session);
    events.connect(code.clone(), &session.borrow());
    let play = PlayPresentation::new(&session, &render, &Rc::new(RefCell::new(DockState::new())), &events);
    play.enter(None).unwrap();
    events.deliver(&session);
    code.take();

    let job_id = session
        .borrow_mut()
        .enqueue_job(EditorJobKind::BuildScripts, "Build Scripts");
    session.borrow_mut().start_job(job_id);
    let mut service = BuildService::new();
    service.active = Some(ActiveBuild {
        job_id,
        kind: BuildKind::Scripts,
        roles: BuildRoles::CLIENT,
        cancel: BuildCancelHandle::new(),
        worker: None,
        route: None,
    });
    service
        .script_tx
        .send(BuildScriptsMessage::Done(Box::new(BuildScriptsCompletion {
            job_id,
            built: client_scripts(None),
            failure: None,
        })))
        .unwrap();
    let mut update = service.poll(&mut session.borrow_mut());
    update.complete_script_builds(&session, || play.exit());
    service.continue_pending_builds(&mut session.borrow_mut(), &mut update);
    assert!(update.extension_reload.is_some());
    assert!(session.borrow().play_session_state().can_enter());
    assert_eq!(
        code.take(),
        ["hook exitingPlayMode in Playing", "hook enteringEditMode in Edit",]
    );
    update.complete_script_builds(&session, || panic!("the outcome was already completed"));
    play.restore_tab_after_play();
    assert!(code.take().is_empty());
    events.disconnect();
    events.deliver(&session);
    assert!(code.take().is_empty());
    render.shutdown();
}

fn client_scripts(descriptor_warning: Option<&str>) -> BuiltScripts {
    BuiltScripts {
        client: Some(script_outcome(descriptor_warning)),
        server: None,
    }
}

fn script_outcome(descriptor_warning: Option<&str>) -> BuildOutcome {
    BuildOutcome {
        output_dir: "/tmp/workflow-output".into(),
        editor_metadata: Some(acacia_editor::project::EditorScriptMetadata {
            behaviors: Vec::new(),
            reference_metadata: acacia_editor::state::SerializedReferenceEditorMetadata::from_field_map(
                &Default::default(),
            ),
            descriptor_warning: descriptor_warning.map(str::to_owned),
            descriptor_level: descriptor_warning.map(|_| acacia_editor::state::ConsoleLevel::Warn),
        }),
        info_message: "Built scripts".into(),
        script_assembly_path: Some("/tmp/workflow-output/GameAssembly.dll".into()),
    }
}

#[test]
fn reload_policies_and_the_reload_lock_do_not_stop_play() {
    use acacia_editor::session::{ScriptChangePolicy, ScriptReloadState};
    use acacia_editor::test_play_backend::{Backend, session};

    crate::initialize_editor_registry();
    for (policy, locked, expected) in [
        (ScriptChangePolicy::ReloadAndContinue, false, ScriptReloadState::Idle),
        (
            ScriptChangePolicy::ReloadAfterPlay,
            false,
            ScriptReloadState::ReloadPending,
        ),
        (
            ScriptChangePolicy::StopPlayAndReload,
            true,
            ScriptReloadState::ReloadPending,
        ),
    ] {
        let session = RefCell::new(session(Backend::default()));
        session.borrow_mut().set_script_change_policy(policy);
        session.borrow_mut().enter_play_mode().unwrap();
        if locked {
            session.borrow_mut().lock_script_reload();
        }
        let result = crate::script_build::apply_script_build(&session, script_outcome(None), false, false, || {
            panic!("this policy or reload lock must keep Play running")
        });
        assert!(result.is_success(), "{result:?}");
        assert!(session.borrow().play_session_state().is_active());
        assert_eq!(session.borrow().script_reload_state(), expected);
        session.borrow_mut().exit_play_mode().unwrap();
    }
}

#[test]
fn failed_extension_reload_reports_once_and_refreshes_console_and_inspector() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    std::fs::write(project.path().join("acacia.toml"), "not a project manifest").unwrap();
    let mut state = acacia_editor::state::EditorState::default();
    state.set_project("broken-reload", project.path().display().to_string(), "ready");
    let services = crate::editor_services::fixture::services_for_session(EditorSession::from_state(state));
    let mut update = BuildUpdate {
        extension_reload: Some(EditorExtensionReload { assembly: None }),
        ..Default::default()
    };

    update.complete_extensions(&services);

    assert!(update.refresh_hints.contains(&EditorRefreshHint::Console));
    assert!(update.refresh_hints.contains(&EditorRefreshHint::Inspector));
    let snapshot = services.session().borrow().snapshot();
    let entries: Vec<_> = snapshot
        .console_entries
        .iter()
        .filter(|entry| entry.source == "editor extensions")
        .collect();
    assert_eq!(entries.len(), 1, "{entries:?}");
    assert_eq!(entries[0].level, acacia_editor::state::ConsoleLevel::Warn);
    assert!(entries[0].message.contains("Reloading editor plugins failed:"));
    assert!(entries[0].message.contains("Previously loaded code keeps running."));
}
