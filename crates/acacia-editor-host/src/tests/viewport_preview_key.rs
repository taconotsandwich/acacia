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
