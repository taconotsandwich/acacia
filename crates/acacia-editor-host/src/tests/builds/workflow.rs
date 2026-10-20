use super::*;

fn render() -> RenderCoordinator {
    use crate::render_coordinator::VisibleRenderers;
    use crate::viewport_contract::ViewportRenderer;
    RenderCoordinator::new(
        VisibleRenderers {
            viewport: ViewportRenderer::new(1, 1),
            asset_preview: ViewportRenderer::new(1, 1),
            game_view: ViewportRenderer::new(1, 1),
        },
        0,
    )
}

#[test]
fn successful_script_completion_reports_warning_and_play_once_but_cancelled_completion_does_neither(
) {
    for cancelled in [false, true] {
        let mut session = EditorSession::new();
        let job_id = session.enqueue_job(EditorJobKind::BuildScripts, "Build Scripts");
        session.start_job(job_id);
        let mut service = BuildService::new();
        service.active = Some(ActiveBuild {
            job_id,
            kind: BuildKind::Scripts,
            cancel: BuildCancelHandle::new(),
            worker: None,
        });
        service.follow_up = Some((job_id, BuildFollowUp::Play));
        if cancelled {
            assert!(service.cancel_job(&mut session, job_id));
        }
        service
            .script_tx
            .send(BuildScriptsCompletion::Success {
                job_id,
                outcome: BuildOutcome {
                    output_dir: "/tmp/workflow-output".into(),
                    behaviors: Vec::new(),
                    reference_metadata:
                        acacia_editor::state::SerializedReferenceEditorMetadata::from_field_map(
                            &Default::default(),
                        ),
                    info_message: "Built scripts".into(),
                    descriptor_warning: Some("Missing field descriptors".into()),
                    descriptor_level: Some(acacia_editor::state::ConsoleLevel::Warn),
                    script_assembly_path: Some("/tmp/workflow-output/GameAssembly.dll".into()),
                },
            })
            .unwrap();
        let render = render();
        let update = service.poll(&mut session, &render);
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
            job_status(&session, job_id),
            Some(if cancelled {
                EditorJobStatus::Cancelled
            } else {
                EditorJobStatus::Succeeded
            })
        );
        assert!(!service.is_building());
        let next = service.poll(&mut session, &render);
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
    service.follow_up = Some((plugins, BuildFollowUp::ScriptsThenPlay));
    assert_eq!(service.take_follow_up(scripts), BuildFollowUp::None);
    assert_eq!(
        service.take_follow_up(plugins),
        BuildFollowUp::ScriptsThenPlay
    );
    assert_eq!(service.take_follow_up(plugins), BuildFollowUp::None);
}

#[test]
fn a_successful_empty_script_build_completes_the_requested_play_chain() {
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
    let (mut session, _) = EditorSession::open_project(project.path()).unwrap();
    let mut service = BuildService::new();
    let mut update = BuildUpdate::default();
    service.continue_build(&mut session, BuildFollowUp::ScriptsThenPlay, &mut update);
    assert!(update.enter_play);
    assert!(!service.is_building());
    assert!(service.follow_up.is_none());
    assert!(session.jobs().is_empty());
}
