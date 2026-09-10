use super::*;

#[test]
fn world_snapshot_restores_root_pose_morphs_and_next_evaluation() {
    let (mut app, entity) = scene(AnimationUpdateMode::Frame);
    tick(&mut app, 0.25, FrameExecution::UpdateOnly);
    let saved = AnimationSnapshot::capture(&app.world, entity).unwrap();
    let mut saved = AnimationSnapshot::from_bytes(&saved.to_bytes().unwrap()).unwrap();
    tick(&mut app, 0.125, FrameExecution::UpdateOnly);
    let expected = AnimationSnapshot::capture(&app.world, entity)
        .unwrap()
        .to_bytes()
        .unwrap();
    saved.restore(&mut app.world).unwrap();
    tick(&mut app, 0.125, FrameExecution::UpdateOnly);
    assert_eq!(
        AnimationSnapshot::capture(&app.world, entity)
            .unwrap()
            .to_bytes()
            .unwrap(),
        expected
    );
}

#[test]
fn fixed_snapshot_preserves_presentation_endpoints_without_advancing_cursors() {
    let (mut app, entity) = scene(AnimationUpdateMode::Fixed);
    tick(&mut app, 0.1, FrameExecution::UpdateOnly);
    tick(&mut app, 0.1, FrameExecution::UpdateOnly);
    let mut saved = AnimationSnapshot::capture(&app.world, entity).unwrap();
    let saved_cursor = cursor(&app, entity);
    let expected = {
        let cache = app.world.resource::<AnimationEvaluationCache>();
        let history = &cache.entries[&entity].pose_history;
        (history.previous.clone(), history.current.clone())
    };
    tick(&mut app, 0.2, FrameExecution::UpdateOnly);
    saved.restore(&mut app.world).unwrap();
    app.world.resource_mut::<FixedTimestep>().accumulator = 0.05;
    tick(&mut app, 0.0, FrameExecution::RenderOnly);
    close(cursor(&app, entity), saved_cursor);
    let cache = app.world.resource::<AnimationEvaluationCache>();
    let history = &cache.entries[&entity].pose_history;
    assert_eq!(history.previous, expected.0);
    assert_eq!(history.current, expected.1);
}

#[test]
fn changed_world_bindings_reject_restore_without_partial_changes() {
    let (mut app, entity) = scene(AnimationUpdateMode::Frame);
    tick(&mut app, 0.25, FrameExecution::UpdateOnly);
    let mut saved = AnimationSnapshot::capture(&app.world, entity).unwrap();
    tick(&mut app, 0.125, FrameExecution::UpdateOnly);
    let before_pose = app
        .world
        .get::<PoseOutput>(entity)
        .unwrap()
        .local_transforms
        .clone();
    let before_animator = app
        .world
        .get::<Animator3D>(entity)
        .unwrap()
        .capture_state()
        .unwrap()
        .to_bytes()
        .unwrap();
    app.world.remove::<MorphWeights>(entity);
    assert!(saved.restore(&mut app.world).is_err());
    assert_eq!(
        app.world
            .get::<PoseOutput>(entity)
            .unwrap()
            .local_transforms,
        before_pose
    );
    assert_eq!(
        app.world
            .get::<Animator3D>(entity)
            .unwrap()
            .capture_state()
            .unwrap()
            .to_bytes()
            .unwrap(),
        before_animator
    );
}
