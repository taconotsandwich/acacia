//! A timeline beside 3D animation in the editor: a 3D clip does not open as a
//! timeline, and a timeline's scrub preview keeps the rules a clip's and a
//! montage's keep.

use acacia_animation3d_editor::project::create_animation_clip_asset;
use acacia_editor::project::{create_project_into_state, get_project_asset_by_path};
use acacia_editor::state::EditorState;
use acacia_timeline_editor::project::selected_timeline_view;

mod preview_rules;

#[test]
fn selected_timeline_view_ignores_animation_clip3d() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();

    let relative_path =
        create_animation_clip_asset(&service, &mut state, "Idle", 2.5, 24.0).unwrap();
    let asset_id = get_project_asset_by_path(&service, &state, &relative_path)
        .expect("asset lookup succeeds")
        .expect("registered animation clip asset")
        .id;
    state.select_asset(&asset_id);

    assert!(
        selected_timeline_view(&state).is_none(),
        "animation clips must not open as fake Timeline sequences"
    );
}
