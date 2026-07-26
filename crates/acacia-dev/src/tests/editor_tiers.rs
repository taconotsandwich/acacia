#[test]
fn replay_tier_is_route_schema_and_session_focused() {
    let steps = replay_steps();
    assert_eq!(steps.len(), 5);
    assert!(steps
        .iter()
        .any(|step| step.args.contains(&"protocol::tests::")));
    assert!(steps
        .iter()
        .any(|step| step.args.contains(&"registry_contract")));
    assert!(steps
        .iter()
        .any(|step| step.args.contains(&"registry_architecture")));
    assert!(steps
        .iter()
        .any(|step| step.args.contains(&"route_schema_and_session_replay")));
    let cli = steps
        .iter()
        .find(|step| {
            step.args
                .contains(&"editor::session_log_records_replayable_requests_and_responses")
        })
        .expect("replay tier should exercise the editor CLI session log");
    assert!(cli.args.contains(&"acacia-editor-cli"));
}

#[test]
fn ui_doc_and_input_tiers_are_focused_on_route_snapshots() {
    let ui_doc = ui_doc_steps();
    assert_eq!(ui_doc.len(), 1);
    assert!(ui_doc[0].args.contains(&"ux_snapshots"));
    assert!(ui_doc[0].args.contains(&"ui_document_style"));

    let input = input_steps();
    assert_eq!(input.len(), 2);
    assert!(input.iter().any(|step| step.args.contains(&"input_route")));
    assert!(input
        .iter()
        .any(|step| step.args.contains(&"input_injection") && step.args.contains(&"--no-run")));
}

#[test]
fn viewport_tier_stays_headless_and_model_focused() {
    let steps = viewport_steps();
    assert_eq!(steps.len(), 3);
    assert!(steps.iter().all(|step| step.kind == StepKind::Command));
    assert!(steps.iter().any(|step| step
        .args
        .contains(&"scaled_overlay_pointer_maps_viewport_position_to_canvas_layout")));
    let reload = steps
        .iter()
        .find(|step| step.args.contains(&"reload_world_does_not_accumulate_entities"))
        .expect("viewport verification must exercise world reload");
    assert_eq!(reload.timeout, Duration::from_secs(600));
    assert!(steps.iter().any(|step| step
        .args
        .contains(&"execute_command_runs_builtins_on_preview_world")));
}
