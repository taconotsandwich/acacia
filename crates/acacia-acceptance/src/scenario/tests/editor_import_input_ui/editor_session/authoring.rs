use acacia_editor::{
    session::EditorRefreshHint,
    state::{NewNodeParent, NodeDimension},
};

use super::support::{
    assert_canonical_generated_node_id, assert_plain_success, created_projection,
    disabled_projection, enabled_projection, project_session, renamed_projection,
    selected_projection, DirectEditorFixture, CAMERA_ID, DISABLED_ROOT_ID, WORLD_ROOT_ID,
};

const WORLD_EDIT_HINTS: &[EditorRefreshHint] = &[
    EditorRefreshHint::World,
    EditorRefreshHint::Inspector,
    EditorRefreshHint::Console,
    EditorRefreshHint::History,
];

#[test]
fn create_action_matches_the_reviewed_model_selection_dirty_and_history_projection() {
    let mut fixture = DirectEditorFixture::open();

    let (result, created_id) = fixture.session.create_node_with_options(
        Some("Gameplay Root"),
        NewNodeParent::TopLevel,
        None,
        NodeDimension::D3,
    );

    assert_plain_success(&result, "world nodes", WORLD_EDIT_HINTS);
    let created_id = created_id.expect("successful create must return its node identity");
    assert_canonical_generated_node_id(&created_id);
    assert_eq!(
        project_session(&fixture.session),
        created_projection(&created_id)
    );
    let snapshot = fixture.session.snapshot();
    let root_ids = snapshot
        .nodes
        .iter()
        .filter(|node| node.parent_id.is_none())
        .map(|node| node.id.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        root_ids,
        [WORLD_ROOT_ID, DISABLED_ROOT_ID, created_id.as_str()],
        "create-at-top-level must preserve the two valid reviewed roots and append one root"
    );

    fixture.finish();
}

#[test]
fn select_action_matches_the_reviewed_model_selection_dirty_and_history_projection() {
    let mut fixture = DirectEditorFixture::open();

    let result = fixture.session.select_node(CAMERA_ID);

    assert_plain_success(
        &result,
        "editor",
        &[
            EditorRefreshHint::Inspector,
            EditorRefreshHint::Console,
            EditorRefreshHint::History,
        ],
    );
    assert_eq!(project_session(&fixture.session), selected_projection());

    fixture.finish();
}

#[test]
fn rename_action_matches_the_reviewed_model_selection_dirty_and_history_projection() {
    let mut fixture = DirectEditorFixture::open();

    let result = fixture.session.rename_node(CAMERA_ID, "Gameplay Camera");

    assert_plain_success(&result, "inspector", WORLD_EDIT_HINTS);
    assert_eq!(
        project_session(&fixture.session),
        renamed_projection("Gameplay Camera")
    );

    fixture.finish();
}

#[test]
fn disable_action_matches_the_reviewed_model_selection_dirty_and_history_projection() {
    let mut fixture = DirectEditorFixture::open();

    let result = fixture.session.set_node_active(CAMERA_ID, false);

    assert_plain_success(&result, "world nodes", WORLD_EDIT_HINTS);
    assert_eq!(project_session(&fixture.session), disabled_projection());

    fixture.finish();
}

#[test]
fn enable_action_matches_the_reviewed_model_selection_dirty_and_history_projection() {
    let mut fixture = DirectEditorFixture::open();

    let result = fixture.session.set_node_active(DISABLED_ROOT_ID, true);

    assert_plain_success(&result, "world nodes", WORLD_EDIT_HINTS);
    assert_eq!(project_session(&fixture.session), enabled_projection());

    fixture.finish();
}
