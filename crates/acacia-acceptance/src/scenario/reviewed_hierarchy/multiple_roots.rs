#[cfg(test)]
use super::contract::{CallbackCommandProjection, CallbackRefreshHint};
use super::{
    contract::{
        finish, qualify_callback_identity, require_equal, CallbackDropZone, CallbackStatus,
        HierarchyCallbackObservation, HierarchyUiOracleError,
    },
    expected::{initial_rows, initial_state, moved_camera_rows, moved_camera_state},
    fixture::{CAMERA_ID, WORLD_CHILD_ID, WORLD_ROOT_ID},
};

pub(super) fn qualify_multiple_root_drag(
    observation: &HierarchyCallbackObservation,
) -> Result<(), HierarchyUiOracleError> {
    let mut violations = Vec::new();
    qualify_callback_identity(
        &mut violations,
        observation,
        CAMERA_ID,
        WORLD_ROOT_ID,
        CallbackDropZone::Before,
    );
    require_equal(
        &mut violations,
        "pre-drag editor state",
        &observation.before,
        &initial_state(),
    );
    require_equal(
        &mut violations,
        "pre-drag Slint hierarchy rows",
        &observation.rows_before,
        &initial_rows(None),
    );
    require_equal(
        &mut violations,
        "post-drag command status",
        &observation.command.status,
        &CallbackStatus::Succeeded,
    );
    require_equal(
        &mut violations,
        "post-drag command error kind",
        &observation.command.error_kind,
        &None,
    );
    if !observation.command.message.contains(CAMERA_ID) {
        violations.push("post-drag command message does not identify Camera".to_owned());
    }
    let expected_after = moved_camera_state();
    require_equal(
        &mut violations,
        "post-drag world projection",
        &observation.after.world,
        &expected_after.world,
    );
    require_equal(
        &mut violations,
        "post-drag selection projection",
        &observation.after.selection,
        &expected_after.selection,
    );
    require_equal(
        &mut violations,
        "post-drag Slint hierarchy rows",
        &observation.rows_after,
        &moved_camera_rows(),
    );
    qualify_no_failure_diagnostic(&mut violations, observation);
    qualify_world_subtree_unchanged(&mut violations, observation);
    finish(violations)
}

fn qualify_no_failure_diagnostic(
    violations: &mut Vec<String>,
    observation: &HierarchyCallbackObservation,
) {
    for diagnostic in &observation.appended_diagnostics {
        if matches!(diagnostic.level.as_str(), "Warn" | "Error") {
            violations.push(format!(
                "successful drop emitted a failure diagnostic: {}",
                diagnostic.detail
            ));
        }
    }
}

#[cfg(test)]
#[must_use]
fn reviewed_command() -> CallbackCommandProjection {
    CallbackCommandProjection {
        status: CallbackStatus::Succeeded,
        message: format!("Moved node {CAMERA_ID}."),
        source: "world nodes".to_owned(),
        error_kind: None,
        refresh_hints: vec![
            CallbackRefreshHint::World,
            CallbackRefreshHint::Inspector,
            CallbackRefreshHint::Console,
            CallbackRefreshHint::History,
        ],
        has_history_replay: false,
    }
}

fn qualify_world_subtree_unchanged(
    violations: &mut Vec<String>,
    observation: &HierarchyCallbackObservation,
) {
    let before_world = observation
        .before
        .world
        .nodes
        .iter()
        .find(|node| node.id == WORLD_ROOT_ID);
    let after_world = observation
        .after
        .world
        .nodes
        .iter()
        .find(|node| node.id == WORLD_ROOT_ID);
    let before_child = observation
        .before
        .world
        .nodes
        .iter()
        .find(|node| node.id == WORLD_CHILD_ID);
    let after_child = observation
        .after
        .world
        .nodes
        .iter()
        .find(|node| node.id == WORLD_CHILD_ID);
    match (before_world, after_world) {
        (Some(before), Some(after)) => {
            let mut expected = before.clone();
            expected.order = 1;
            require_equal(
                violations,
                "World root apart from its reviewed root order",
                after,
                &expected,
            );
        }
        _ => violations.push("World root is absent before or after the callback".to_owned()),
    }
    match (before_child, after_child) {
        (Some(before), Some(after)) => {
            require_equal(violations, "World child projection", after, before)
        }
        _ => violations.push("World child is absent before or after the callback".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::super::contract::{HierarchyCallbackObservation, UiDiagnosticProjection};
    use super::*;

    #[test]
    fn exact_multiple_root_callback_observation_qualifies() {
        qualify_multiple_root_drag(&exact_observation())
            .expect("exact multiple-root callback observation should qualify");
    }

    #[test]
    fn wrong_root_order_is_rejected() {
        let mut observation = exact_observation();
        observation
            .after
            .world
            .nodes
            .iter_mut()
            .find(|node| node.id == WORLD_ROOT_ID)
            .expect("World projection")
            .order = 0;

        let error = qualify_multiple_root_drag(&observation)
            .expect_err("a wrong root order must not qualify");

        assert!(error
            .violations()
            .iter()
            .any(|violation| violation.contains("post-drag world projection")));
    }

    #[test]
    fn damaged_world_subtree_is_rejected() {
        let mut observation = exact_observation();
        observation
            .after
            .world
            .nodes
            .iter_mut()
            .find(|node| node.id == WORLD_CHILD_ID)
            .expect("World child projection")
            .parent_id = None;

        let error = qualify_multiple_root_drag(&observation)
            .expect_err("a damaged World subtree must not qualify");

        assert!(error
            .violations()
            .iter()
            .any(|violation| violation.contains("World child projection")));
    }

    #[test]
    fn missing_camera_selection_is_rejected() {
        let mut observation = exact_observation();
        observation.after.selection.node_id.clear();
        observation.after.selection.node_ids.clear();

        let error = qualify_multiple_root_drag(&observation)
            .expect_err("missing Camera selection must not qualify");

        assert!(error
            .violations()
            .iter()
            .any(|violation| violation.contains("post-drag selection projection")));
    }

    #[test]
    fn successful_drop_with_appended_error_is_rejected() {
        let mut observation = exact_observation();
        observation
            .appended_diagnostics
            .push(UiDiagnosticProjection {
                level: "Error".to_owned(),
                summary: "unexpected".to_owned(),
                detail: "unexpected".to_owned(),
                source: "world nodes".to_owned(),
            });

        let error = qualify_multiple_root_drag(&observation)
            .expect_err("an unexpected success-path diagnostic must not qualify");

        assert!(error
            .violations()
            .iter()
            .any(|violation| violation.contains("failure diagnostic")));
    }

    fn exact_observation() -> HierarchyCallbackObservation {
        HierarchyCallbackObservation {
            callback_invocation_count: 1,
            source_id: CAMERA_ID.to_owned(),
            target_id: WORLD_ROOT_ID.to_owned(),
            drop_zone: CallbackDropZone::Before,
            before: initial_state(),
            after: moved_camera_state(),
            rows_before: initial_rows(None),
            rows_after: moved_camera_rows(),
            appended_diagnostics: Vec::new(),
            command: reviewed_command(),
            drag_active_after: false,
        }
    }
}
