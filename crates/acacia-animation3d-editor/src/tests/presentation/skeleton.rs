use super::*;
use acacia_editor::state::{AssetEntry, EditorState, SkeletonBoneView, SkeletonInspectionView};

#[test]
fn a_skeleton_opens_a_provider_unless_the_world_view_draws_3d() {
    crate::initialize_editor_registry();
    use acacia_editor::presentation::preview::provider::{
        AssetPreviewProvider, asset_preview_provider_for,
    };

    let skeleton = AssetEntry::new(
        "skeleton",
        "Skeleton",
        "acacia.animation3d.skeleton",
        "assets/model.fbx#skeleton.acaciadata",
    );
    let providers = [AssetPreviewProvider {
        id: "data".into(),
        display_name: "data".into(),
        extensions: vec![".acaciadata".into()],
        ..Default::default()
    }];
    let selected = |renders_3d| {
        asset_preview_provider_for(&providers, &skeleton, renders_3d)
            .map(|provider| provider.id.clone())
    };
    assert_eq!(selected(false).as_deref(), Some("data"));
    assert_eq!(selected(true), None);
}

fn pose() -> SkeletonPoseView {
    let parents = [None, Some(0), Some(0), Some(1), Some(2)];
    let paths = [
        vec!["root"],
        vec!["root", "left"],
        vec!["root", "right"],
        vec!["root", "left", "tip"],
        vec!["root", "right", "tip"],
    ];
    SkeletonPoseView {
        bones: (0..5)
            .map(|index| SkeletonBoneView {
                index,
                parent: parents[index],
                path: paths[index].iter().map(|value| value.to_string()).collect(),
                rest_translation: [0.0; 3],
                rest_rotation: [0.0, 0.0, 0.0, 1.0],
                rest_scale: [1.0; 3],
                rest_model: glam::Mat4::IDENTITY.to_cols_array(),
                inverse_bind: glam::Mat4::IDENTITY.to_cols_array(),
                bind_model: glam::Mat4::IDENTITY.to_cols_array(),
            })
            .collect(),
        bounds_min: [0.0; 3],
        bounds_max: [1.0; 3],
    }
}

#[test]
fn hierarchy_uses_preorder_and_retains_selected_identity_across_duplicate_names() {
    let rows = skeleton_rows(&pose(), Some(4), &HashSet::new(), "");
    let ids: Vec<_> = rows.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(ids, ["bone:0", "bone:1", "bone:3", "bone:2", "bone:4"]);
    assert_eq!(
        rows.iter().map(|row| row.depth).collect::<Vec<_>>(),
        [0, 1, 2, 1, 2]
    );
    assert!(rows[4].selected);
    assert!(!rows[2].selected);
    assert_eq!(selected_bone("bone:5", &pose()), None);
}

#[test]
fn filtering_reveals_matching_ancestors_despite_collapsed_rows() {
    let collapsed = HashSet::from(["bone:0".into()]);
    assert_eq!(skeleton_rows(&pose(), None, &collapsed, "").len(), 1);
    let rows = skeleton_rows(&pose(), None, &collapsed, "right / tip");
    assert_eq!(
        rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
        ["bone:0", "bone:2", "bone:4"]
    );
    assert!(rows.iter().all(|row| row.expanded));
}

#[test]
fn matrices_are_read_only_and_respect_an_inspector_locked_to_another_asset() {
    crate::initialize_editor_registry();
    let mut state = EditorState::default();
    state.set_assets(vec![AssetEntry::new(
        "skeleton",
        "Skeleton",
        "acacia.animation3d.skeleton",
        "assets/model.fbx#skeleton.acaciadata",
    )]);
    state.select_asset("skeleton");
    let mut snapshot = state.snapshot();
    snapshot.inspector_skeleton_inspection = Some(SkeletonInspectionView {
        asset_id: "skeleton".into(),
        asset_name: "Skeleton".into(),
        object_sha256: "digest".into(),
        data: Ok(pose()),
    });
    let rows = skeleton_inspector_rows(&snapshot, "bone:4");
    assert!(!rows.is_empty());
    assert!(rows.iter().all(|row| !row.editable));
    assert!(
        rows.iter()
            .any(|row| row.group == "Bind model" && row.name == "Row 3")
    );
    // Selecting another asset does not replace the locked Inspector's skeleton.
    snapshot.selected_asset_id = "other".into();
    let locked = skeleton_inspector_rows(&snapshot, "");
    assert!(
        locked
            .iter()
            .any(|row| row.group == "Skeleton" && row.name == "Bones")
    );
    snapshot.inspector_target_id = "other".into();
    assert!(skeleton_inspector_rows(&snapshot, "bone:4").is_empty());
}
