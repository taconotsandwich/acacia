use acacia_editor::session::{EditorRefreshHint, EditorSession};

use super::support::{
    assert_plain_success, assert_project_root, project_session, read_world_bytes,
    reopened_saved_projection, saved_projection, DirectEditorFixture, CAMERA_ID,
    EXPECTED_SAVED_WORLD, FIXTURE_NAME,
};

#[test]
fn save_and_reopen_match_exact_reviewed_disk_bytes_and_semantic_projection() {
    let mut fixture = DirectEditorFixture::open();
    let initial_bytes = read_world_bytes(&fixture);
    assert_ne!(initial_bytes, EXPECTED_SAVED_WORLD.as_bytes());

    let rename = fixture.session.rename_node(CAMERA_ID, "Main Camera");
    assert_plain_success(
        &rename,
        "inspector",
        &[
            EditorRefreshHint::World,
            EditorRefreshHint::Inspector,
            EditorRefreshHint::Console,
            EditorRefreshHint::History,
        ],
    );

    let save = fixture.session.save_world();
    assert_plain_success(
        &save,
        "project",
        &[EditorRefreshHint::World, EditorRefreshHint::Console],
    );
    assert_eq!(
        read_world_bytes(&fixture),
        EXPECTED_SAVED_WORLD.as_bytes(),
        "saved bytes must equal the independently reviewed canonical world"
    );
    assert_eq!(project_session(&fixture.session), saved_projection());

    let (reopened, loaded) =
        EditorSession::open_project(fixture.working_root()).expect("reopen saved project");
    assert_eq!(loaded.name, FIXTURE_NAME);
    assert_eq!(loaded.project_dir, fixture.working_root());
    fixture.session = reopened;

    assert_project_root(&fixture.session, fixture.working_root());
    assert_eq!(
        read_world_bytes(&fixture),
        EXPECTED_SAVED_WORLD.as_bytes(),
        "reopen must not rewrite the reviewed disk bytes"
    );
    assert_eq!(
        project_session(&fixture.session),
        reopened_saved_projection(),
        "reopened semantics must match the independently authored projection with clean dirty state"
    );

    fixture.finish();
}
