use super::ViewportPreviewKey;
use acacia_core::AssetId;

#[test]
fn a_clips_new_frames_keep_the_orbit_and_another_clip_or_skeleton_reframes() {
    let skeleton = AssetId::new();
    let key = |asset_id: &str, skeleton_id, revision, selected| ViewportPreviewKey::Clip {
        asset_id: asset_id.into(),
        skeleton_id,
        revision,
        selected,
    };
    let first = key("clip", Some(skeleton), 1, None);
    assert!(!first.preserves_clip_framing(None));
    assert!(!first.preserves_clip_framing(Some(&ViewportPreviewKey::World)));
    assert!(key("clip", Some(skeleton), 2, Some(1)).preserves_clip_framing(Some(&first)));
    assert!(!key("other", Some(skeleton), 2, None).preserves_clip_framing(Some(&first)));
    assert!(!key("clip", Some(AssetId::new()), 2, None).preserves_clip_framing(Some(&first)));
    assert!(!key("clip", None, 2, None).preserves_clip_framing(Some(&first)));
}

#[test]
fn montage_edits_and_scrubbing_keep_the_orbit_until_another_asset_shows() {
    let asset_id = AssetId::new();
    let key = |asset_id, draft_revision, preview_revision| ViewportPreviewKey::Montage {
        asset_id,
        draft_revision,
        preview_revision,
    };
    let opened = key(asset_id, 0, 0);
    assert!(!opened.preserves_retarget_framing(None));
    assert!(!opened.preserves_retarget_framing(Some(&ViewportPreviewKey::World)));
    assert_ne!(key(asset_id, 1, 0), opened);
    assert_ne!(key(asset_id, 0, 1), opened);
    assert!(key(asset_id, 1, 0).preserves_retarget_framing(Some(&opened)));
    assert!(key(asset_id, 0, 1).preserves_retarget_framing(Some(&opened)));
    assert!(!key(AssetId::new(), 0, 0).preserves_retarget_framing(Some(&opened)));
}

#[test]
fn motion_database_edits_and_scrubbing_keep_the_orbit_until_another_asset_shows() {
    let asset_id = AssetId::new();
    let key = |asset_id, draft_revision, preview_revision| ViewportPreviewKey::MotionDatabase {
        asset_id,
        draft_revision,
        preview_revision,
    };
    let opened = key(asset_id, 0, 0);
    assert!(!opened.preserves_retarget_framing(None));
    assert!(!opened.preserves_retarget_framing(Some(&ViewportPreviewKey::World)));
    assert_ne!(key(asset_id, 1, 0), opened);
    assert_ne!(key(asset_id, 0, 1), opened);
    assert!(key(asset_id, 1, 0).preserves_retarget_framing(Some(&opened)));
    assert!(key(asset_id, 0, 1).preserves_retarget_framing(Some(&opened)));
    assert!(!key(AssetId::new(), 0, 0).preserves_retarget_framing(Some(&opened)));
}

#[test]
fn retarget_skeleton_changes_reframe_while_scrubbing_preserves_orbit() {
    let asset_id = AssetId::new();
    let source_skeleton = AssetId::new();
    let target_skeleton = AssetId::new();
    let key = |source_skeleton, target_skeleton, clip_id, revision| ViewportPreviewKey::Retarget {
        asset_id,
        clip_id,
        source_skeleton,
        target_skeleton,
        draft_revision: revision,
        preview_revision: revision,
    };
    let rest = key(source_skeleton, target_skeleton, None, 0);
    assert!(!rest.preserves_retarget_framing(None));
    assert!(!rest.preserves_retarget_framing(Some(&ViewportPreviewKey::World)));
    let edited = key(source_skeleton, target_skeleton, None, 1);
    assert!(edited.preserves_retarget_framing(Some(&rest)));
    assert!(!key(AssetId::new(), target_skeleton, None, 1).preserves_retarget_framing(Some(&rest)));
    assert!(!key(source_skeleton, AssetId::new(), None, 1).preserves_retarget_framing(Some(&rest)));

    let clip = Some(AssetId::new());
    let playing = key(source_skeleton, target_skeleton, clip, 2);
    assert!(!playing.preserves_retarget_framing(Some(&rest)));
    let scrubbed = key(source_skeleton, target_skeleton, clip, 3);
    assert!(scrubbed.preserves_retarget_framing(Some(&playing)));
    assert!(!rest.preserves_retarget_framing(Some(&playing)));
}

#[cfg(all(
    feature = "editor-package-acacia-animation3d",
    feature = "editor-package-acacia-graph",
    feature = "editor-package-acacia-editor"
))]
#[test]
fn a_solve_redraws_for_each_edit_and_moved_target_and_keeps_the_orbit_for_its_skeleton() {
    let (graph, skeleton) = (AssetId::new(), AssetId::new());
    let key = |asset_id, skeleton, node: &str, revision, preview_revision| ViewportPreviewKey::Ik {
        asset_id,
        skeleton,
        node: Some(node.into()),
        revision,
        preview_revision,
    };
    let opened = key(graph, Some(skeleton), "chain", 1, 0);
    assert!(!opened.preserves_retarget_framing(None));
    assert!(!opened.preserves_retarget_framing(Some(&ViewportPreviewKey::World)));
    for same in [
        key(graph, Some(skeleton), "chain", 2, 0),
        key(graph, Some(skeleton), "chain", 1, 1),
        key(graph, Some(skeleton), "body", 1, 0),
    ] {
        assert_ne!(same, opened);
        assert!(same.preserves_retarget_framing(Some(&opened)));
    }
    let other_skeleton = key(graph, Some(AssetId::new()), "chain", 1, 0);
    assert!(!other_skeleton.preserves_retarget_framing(Some(&opened)));
    let other_graph = key(AssetId::new(), Some(skeleton), "chain", 1, 0);
    assert!(!other_graph.preserves_retarget_framing(Some(&opened)));
}
