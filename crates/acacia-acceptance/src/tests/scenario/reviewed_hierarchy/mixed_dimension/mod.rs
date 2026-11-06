use super::*;

#[test]
fn exact_mixed_dimension_validation_rejection_qualifies() {
    let observation = exact_observation();

    let contained = qualify_mixed_dimension_drop(&observation)
        .expect("the exact contained product failure should qualify");

    assert_eq!(contained.command.status, CallbackStatus::Failed);
    assert_eq!(
        contained.command.error_kind,
        Some(CallbackErrorKind::Validation)
    );
    assert_eq!(contained.reviewed_diagnostics, reviewed_diagnostics());
}

#[test]
fn changing_world_during_rejection_is_rejected() {
    let mut observation = exact_observation();
    observation.after.world.nodes.pop();

    let error =
        qualify_mixed_dimension_drop(&observation).expect_err("world mutation must not qualify");

    assert!(
        error
            .violations()
            .iter()
            .any(|violation| violation.contains("world after rejected drop"))
    );
}

#[test]
fn changing_selection_or_history_during_rejection_is_rejected() {
    let mut observation = exact_observation();
    observation.after.selection.node_id = WORLD_ROOT_ID.to_owned();
    observation.after.history.undo_label = "Move Sprite".to_owned();

    let error = qualify_mixed_dimension_drop(&observation)
        .expect_err("selection or history mutation must not qualify");

    assert!(error.violations().iter().any(|violation| {
        violation.contains("selection after rejected drop")
            || violation.contains("history after rejected drop")
    }));
}

#[test]
fn generic_error_kind_is_not_accepted_as_typed_validation() {
    let mut observation = exact_observation();
    observation.command.error_kind = None;

    let error = qualify_mixed_dimension_drop(&observation)
        .expect_err("an erased validation kind must not qualify");

    assert!(
        error
            .violations()
            .iter()
            .any(|violation| violation.contains("typed failed command error kind"))
    );
}

#[test]
fn altered_ui_diagnostic_is_rejected() {
    let mut observation = exact_observation();
    observation.appended_diagnostics[1].level = "error".to_owned();

    let error = qualify_mixed_dimension_drop(&observation)
        .expect_err("an altered UI diagnostic must not qualify");

    assert!(
        error
            .violations()
            .iter()
            .any(|violation| violation.contains("error diagnostic level"))
    );
}

fn exact_observation() -> HierarchyCallbackObservation {
    let state = selected_sprite_state();
    let rows = initial_rows(Some(SPRITE_ID));
    HierarchyCallbackObservation {
        callback_invocation_count: 1,
        source_id: SPRITE_ID.to_owned(),
        target_id: WORLD_ROOT_ID.to_owned(),
        drop_zone: CallbackDropZone::Inside,
        before: state.clone(),
        after: state,
        rows_before: rows.clone(),
        rows_after: rows,
        appended_diagnostics: reviewed_diagnostics(),
        command: reviewed_command(),
        drag_active_after: false,
    }
}
