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

    let error =
        qualify_multiple_root_drag(&observation).expect_err("a wrong root order must not qualify");

    assert!(
        error
            .violations()
            .iter()
            .any(|violation| violation.contains("post-drag world projection"))
    );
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

    assert!(
        error
            .violations()
            .iter()
            .any(|violation| violation.contains("World child projection"))
    );
}

#[test]
fn missing_camera_selection_is_rejected() {
    let mut observation = exact_observation();
    observation.after.selection.node_id.clear();
    observation.after.selection.node_ids.clear();

    let error = qualify_multiple_root_drag(&observation)
        .expect_err("missing Camera selection must not qualify");

    assert!(
        error
            .violations()
            .iter()
            .any(|violation| violation.contains("post-drag selection projection"))
    );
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

    assert!(
        error
            .violations()
            .iter()
            .any(|violation| violation.contains("failure diagnostic"))
    );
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
