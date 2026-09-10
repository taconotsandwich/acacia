use super::*;
use crate::clip::streaming::{ClipSegment, SegmentedClip};

fn segmented_scene() -> (App, Entity, SegmentedClip) {
    let (mut app, entity) = scene(AnimationUpdateMode::Frame);
    let id = app
        .world
        .get::<Animator3D>(entity)
        .unwrap()
        .graph_instance
        .graph
        .get()
        .unwrap()
        .clip_references[0];
    let handle = app
        .world
        .resource::<AssetServer>()
        .get_handle::<AnimationClip3D>(id)
        .unwrap();
    let baked = handle.get().unwrap().segmented(id, "", 0.5).unwrap();
    assert!(handle.reload_with(baked.clip.clone()));
    tick(&mut app, 0.1, FrameExecution::UpdateOnly);
    (app, entity, baked)
}

fn load_segments(app: &mut App, baked: &SegmentedClip) {
    let server = app.world.resource_mut::<AssetServer>();
    for segment in &baked.segments {
        let key = format!("project://assets/{}.acaciadata", segment.id);
        crate::test_assets::add_asset_catalog(
            server,
            &[(&key, segment.id, ClipSegment::TYPE_NAME)],
        );
        assert!(
            server
                .load_from_bytes::<ClipSegment>(segment.id, &segment.bytes)
                .get()
                .is_some()
        );
    }
}

#[test]
fn checkpoint_rejects_loading_segments_without_starting_loads_or_advancing_state() {
    let (app, entity, baked) = segmented_scene();
    let before = app
        .world
        .get::<Animator3D>(entity)
        .unwrap()
        .capture_state()
        .unwrap()
        .to_bytes()
        .unwrap();
    let error = AnimationSnapshot::capture(&app.world, entity)
        .unwrap_err()
        .to_string();
    assert!(error.contains("must be loaded"), "{error}");
    assert!(
        app.world
            .resource::<AssetServer>()
            .get_handle::<ClipSegment>(baked.segments[1].id)
            .is_none()
    );
    assert_eq!(
        app.world
            .get::<Animator3D>(entity)
            .unwrap()
            .capture_state()
            .unwrap()
            .to_bytes()
            .unwrap(),
        before
    );
}

#[test]
fn restored_checkpoint_pins_future_segments_and_replays_across_the_boundary() {
    let (mut app, entity, baked) = segmented_scene();
    load_segments(&mut app, &baked);
    tick(&mut app, 0.1, FrameExecution::UpdateOnly);
    let saved = AnimationSnapshot::capture(&app.world, entity).unwrap();
    let bytes = saved.to_bytes().unwrap();
    let mut decoded = AnimationSnapshot::from_bytes(&bytes).unwrap();
    decoded.restore(&mut app.world).unwrap();
    drop(saved);
    {
        let server = app.world.resource::<AssetServer>();
        server.update_eviction_pool();
        server.run_eviction(0);
        for segment in &baked.segments {
            assert!(server.get_handle::<ClipSegment>(segment.id).is_some());
        }
    }
    tick(&mut app, 0.6, FrameExecution::UpdateOnly);
    let expected = AnimationSnapshot::capture(&app.world, entity)
        .unwrap()
        .to_bytes()
        .unwrap();
    decoded.restore(&mut app.world).unwrap();
    tick(&mut app, 0.6, FrameExecution::UpdateOnly);
    assert_eq!(
        AnimationSnapshot::capture(&app.world, entity)
            .unwrap()
            .to_bytes()
            .unwrap(),
        expected
    );
}

#[test]
fn reloaded_clip_rejects_restore_before_any_world_mutation() {
    let (mut app, entity) = scene(AnimationUpdateMode::Frame);
    tick(&mut app, 0.1, FrameExecution::UpdateOnly);
    let mut saved = AnimationSnapshot::capture(&app.world, entity).unwrap();
    tick(&mut app, 0.1, FrameExecution::UpdateOnly);
    let before = app
        .world
        .get::<Animator3D>(entity)
        .unwrap()
        .capture_state()
        .unwrap()
        .to_bytes()
        .unwrap();
    let id = app
        .world
        .get::<Animator3D>(entity)
        .unwrap()
        .graph_instance
        .graph
        .get()
        .unwrap()
        .clip_references[0];
    let clip = app
        .world
        .resource::<AssetServer>()
        .get_handle::<AnimationClip3D>(id)
        .unwrap();
    let mut changed = clip.get().unwrap().as_ref().clone();
    changed.sample_rate = 60.0;
    assert!(clip.reload_with(changed));
    assert!(
        saved
            .restore(&mut app.world)
            .unwrap_err()
            .to_string()
            .contains("dependency revisions changed")
    );
    assert_eq!(
        app.world
            .get::<Animator3D>(entity)
            .unwrap()
            .capture_state()
            .unwrap()
            .to_bytes()
            .unwrap(),
        before
    );
}
