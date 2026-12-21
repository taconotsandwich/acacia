use super::*;
use crate::clip::streaming::SegmentedClip;
use crate::ragdoll::RagdollMapping;

/// Split the entity's clip into half-second pose segments, none of them loaded.
fn segment_clip(app: &mut App, entity: Entity) -> SegmentedClip {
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
        .get_handle::<AnimationClip>(id)
        .unwrap();
    let baked = handle.get().unwrap().segmented(id, "", 0.5).unwrap();
    assert!(acacia_loader::engine::handle_reload_with(&handle, baked.clip.clone()));
    baked
}

/// A ragdoll-coupled animator, whose pose feeds simulation, one frame into a
/// segmented clip.
fn segmented_scene() -> (App, Entity, SegmentedClip) {
    let (mut app, entity) = scene(AnimationUpdateMode::Frame);
    app.world.insert(entity, RagdollMapping::default());
    let baked = segment_clip(&mut app, entity);
    tick(&mut app, 0.1, FrameExecution::UpdateOnly);
    (app, entity, baked)
}

fn load_segments(app: &mut App, baked: &SegmentedClip) {
    let server = app.world.resource_mut::<AssetServer>();
    for segment in &baked.segments {
        load_segment(server, segment, None);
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
    let error = AnimationCheckpoint::capture(&app.world, entity)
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
    let saved = AnimationCheckpoint::capture(&app.world, entity).unwrap();
    let cloned = saved.clone();
    let bytes = saved.to_bytes().unwrap();
    let mut decoded = AnimationCheckpoint::from_bytes(&bytes).unwrap();
    decoded.restore(&mut app.world).unwrap();
    drop(saved);
    drop(cloned);
    {
        let server = app.world.resource::<AssetServer>();
        server.update_eviction_pool();
        server.run_eviction(0);
        for segment in &baked.segments {
            assert!(server.get_handle::<ClipSegment>(segment.id).is_some());
        }
    }
    tick(&mut app, 0.6, FrameExecution::UpdateOnly);
    let expected = AnimationCheckpoint::capture(&app.world, entity)
        .unwrap()
        .to_bytes()
        .unwrap();
    decoded.restore(&mut app.world).unwrap();
    tick(&mut app, 0.6, FrameExecution::UpdateOnly);
    assert_eq!(
        AnimationCheckpoint::capture(&app.world, entity)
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
    let mut saved = AnimationCheckpoint::capture(&app.world, entity).unwrap();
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
        .get_handle::<AnimationClip>(id)
        .unwrap();
    let mut changed = clip.get().unwrap().as_ref().clone();
    changed.sample_rate = 60.0;
    assert!(acacia_loader::engine::handle_reload_with(&clip, changed));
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

#[test]
fn uncoupled_checkpoint_needs_no_pose_segment_and_replays_across_a_pending_one() {
    let ids = SceneIds::new();
    let (mut app, entity) = scene_with(AnimationUpdateMode::Frame, ids);
    let baked = segment_clip(&mut app, entity);
    let server = app.world.resource_mut::<AssetServer>();
    load_segment(server, &baked.segments[0], None);
    let pending = load_segment(server, &baked.segments[1], Some(ids.clip));
    for _ in 0..2 {
        tick(&mut app, 0.1, FrameExecution::UpdateOnly);
    }
    let mut saved = AnimationCheckpoint::capture(&app.world, entity).unwrap();
    let mut expected = Vec::new();
    for _ in 0..6 {
        tick(&mut app, 0.1, FrameExecution::UpdateOnly);
        expected.push(
            AnimationCheckpoint::capture(&app.world, entity)
                .unwrap()
                .to_bytes()
                .unwrap(),
        );
    }
    assert!(cursor(&app, entity) > 0.5, "the run crosses into the second segment");
    saved.restore(&mut app.world).unwrap();
    for expected in expected {
        tick(&mut app, 0.1, FrameExecution::UpdateOnly);
        assert_eq!(
            AnimationCheckpoint::capture(&app.world, entity)
                .unwrap()
                .to_bytes()
                .unwrap(),
            expected
        );
    }
    assert_eq!(pending.state(), AssetState::Loading);
}

#[test]
fn motion_matching_checkpoint_still_requires_its_pose_segments() {
    let (mut app, entity, _) = motion_replay::motion_scene();
    segment_clip(&mut app, entity);
    tick(&mut app, 0.1, FrameExecution::UpdateOnly);
    let error = AnimationCheckpoint::capture(&app.world, entity)
        .unwrap_err()
        .to_string();
    assert!(error.contains("must be loaded"), "{error}");
}

#[test]
fn dropping_checkpoint_releases_segment_residency_after_player_despawn() {
    use acacia_loader::{AssetMemoryConfig, Bytes, BytesLoader};
    let (mut app, entity, baked) = segmented_scene();
    load_segments(&mut app, &baked);
    tick(&mut app, 0.1, FrameExecution::UpdateOnly);
    let saved = AnimationCheckpoint::capture(&app.world, entity).unwrap();
    app.world.despawn(entity);
    // Advance both caches so the dead player's requests cannot mask a pin leak.
    tick(&mut app, 0.1, FrameExecution::UpdateOnly);
    let server = app.world.resource_mut::<AssetServer>();
    server.register_loader(BytesLoader);
    let pressure = server.load_from_bytes::<Bytes>(AssetId::new(), &vec![0; 2 * 1024 * 1024]);
    let config = AssetMemoryConfig {
        budget_mb: 1,
        unreferenced_pool_mb: 0,
    };
    assert!(server.enforce_memory_budget(&config).is_some());
    for segment in &baked.segments {
        assert!(server.get_handle::<ClipSegment>(segment.id).is_some());
    }
    drop(saved);
    drop(pressure);
    assert!(server.enforce_memory_budget(&config).is_none());
    for segment in &baked.segments {
        assert!(server.get_handle::<ClipSegment>(segment.id).is_none());
    }
    assert_eq!(server.resident_memory().total_bytes(), 0);
}
