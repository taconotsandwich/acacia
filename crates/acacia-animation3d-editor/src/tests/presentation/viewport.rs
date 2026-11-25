//! The viewport keeps a package preview's orbit while its subject stays and
//! redraws it whenever its key changes; these pin which changes do which.

use super::*;

fn keeps_orbit(key: &Key, shown: &Key) -> bool {
    key.0 == shown.0
}

#[test]
fn a_clips_new_frames_keep_the_orbit_and_another_clip_or_skeleton_reframes() {
    let skeleton = AssetId::new();
    let first = clip_key("clip", Some(skeleton), 1, None);
    let next = clip_key("clip", Some(skeleton), 2, Some(1));
    assert_ne!(next, first);
    assert!(keeps_orbit(&next, &first));
    assert!(!keeps_orbit(
        &clip_key("other", Some(skeleton), 2, None),
        &first
    ));
    assert!(!keeps_orbit(
        &clip_key("clip", Some(AssetId::new()), 2, None),
        &first
    ));
    assert!(!keeps_orbit(&clip_key("clip", None, 2, None), &first));
}

#[test]
fn montage_edits_and_scrubbing_keep_the_orbit_until_another_asset_shows() {
    let asset_id = AssetId::new();
    let key = |asset_id, draft_revision, preview_revision| {
        draft_key("montage", asset_id, draft_revision, preview_revision)
    };
    let opened = key(asset_id, 0, 0);
    assert_ne!(key(asset_id, 1, 0), opened);
    assert_ne!(key(asset_id, 0, 1), opened);
    assert!(keeps_orbit(&key(asset_id, 1, 0), &opened));
    assert!(keeps_orbit(&key(asset_id, 0, 1), &opened));
    assert!(!keeps_orbit(&key(AssetId::new(), 0, 0), &opened));
}

#[test]
fn motion_database_edits_and_scrubbing_keep_the_orbit_until_another_asset_shows() {
    let asset_id = AssetId::new();
    let key = |asset_id, draft_revision, preview_revision| {
        draft_key(
            "motion-database",
            asset_id,
            draft_revision,
            preview_revision,
        )
    };
    let opened = key(asset_id, 0, 0);
    assert_ne!(key(asset_id, 1, 0), opened);
    assert_ne!(key(asset_id, 0, 1), opened);
    assert!(keeps_orbit(&key(asset_id, 1, 0), &opened));
    assert!(keeps_orbit(&key(asset_id, 0, 1), &opened));
    assert!(!keeps_orbit(&key(AssetId::new(), 0, 0), &opened));
    assert!(
        !keeps_orbit(&draft_key("montage", asset_id, 0, 0), &opened),
        "a montage under the same id is another subject"
    );
}

#[test]
fn retarget_skeleton_changes_reframe_while_scrubbing_preserves_orbit() {
    let asset_id = AssetId::new();
    let source_skeleton = AssetId::new();
    let target_skeleton = AssetId::new();
    let key = |source_skeleton, target_skeleton, clip_id, revision| {
        retarget_key(
            asset_id,
            clip_id,
            source_skeleton,
            target_skeleton,
            revision,
            revision,
        )
    };
    let rest = key(source_skeleton, target_skeleton, None, 0);
    let edited = key(source_skeleton, target_skeleton, None, 1);
    assert_ne!(edited, rest);
    assert!(keeps_orbit(&edited, &rest));
    assert!(!keeps_orbit(
        &key(AssetId::new(), target_skeleton, None, 1),
        &rest
    ));
    assert!(!keeps_orbit(
        &key(source_skeleton, AssetId::new(), None, 1),
        &rest
    ));

    let clip = Some(AssetId::new());
    let playing = key(source_skeleton, target_skeleton, clip, 2);
    assert!(!keeps_orbit(&playing, &rest));
    let scrubbed = key(source_skeleton, target_skeleton, clip, 3);
    assert!(keeps_orbit(&scrubbed, &playing));
    assert!(!keeps_orbit(&rest, &playing));
}

#[cfg(feature = "graph")]
#[test]
fn a_solve_redraws_for_each_edit_and_moved_target_and_keeps_the_orbit_for_its_skeleton() {
    let (graph, skeleton) = (AssetId::new(), AssetId::new());
    let key = |asset_id, skeleton, node: &str, revision, preview_revision| {
        ik_key(
            asset_id,
            skeleton,
            Some(node.into()),
            revision,
            preview_revision,
        )
    };
    let opened = key(graph, Some(skeleton), "chain", 1, 0);
    for same in [
        key(graph, Some(skeleton), "chain", 2, 0),
        key(graph, Some(skeleton), "chain", 1, 1),
        key(graph, Some(skeleton), "body", 1, 0),
    ] {
        assert_ne!(same, opened);
        assert!(keeps_orbit(&same, &opened));
    }
    let other_skeleton = key(graph, Some(AssetId::new()), "chain", 1, 0);
    assert!(!keeps_orbit(&other_skeleton, &opened));
    let other_graph = key(AssetId::new(), Some(skeleton), "chain", 1, 0);
    assert!(!keeps_orbit(&other_graph, &opened));
}
