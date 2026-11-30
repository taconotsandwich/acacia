//! A timeline edit aimed at a material: the timeline editor refuses an asset
//! that is not a timeline.

use acacia_editor::project::{
    EditorProjectError, create_material_asset, create_project_into_state,
};
use acacia_editor::state::EditorState;
use acacia_timeline_editor::project::timeline_add_track;

#[test]
fn timeline_edit_rejects_non_timeline_asset() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();
    let (relative_path, asset_id) =
        create_material_asset(&service, &mut state, "metal", [1.0, 1.0, 1.0, 1.0]).unwrap();
    assert!(project_dir.join(&relative_path).exists());
    let asset_id = asset_id.to_string();

    let err =
        timeline_add_track(&service, &mut state, &asset_id, "X", "TransformPosition").unwrap_err();
    assert!(matches!(err, EditorProjectError::NotEditableDataAsset(_)));
}
