use super::*;

#[test]
fn world_snapshot_restores_root_pose_morphs_and_next_evaluation() {
    let (mut app, entity) = scene(AnimationUpdateMode::Frame);
    tick(&mut app, 0.25, FrameExecution::UpdateOnly);
    let saved = AnimationCheckpoint::capture(&app.world, entity).unwrap();
    let mut saved = AnimationCheckpoint::from_bytes(&saved.to_bytes().unwrap()).unwrap();
    tick(&mut app, 0.125, FrameExecution::UpdateOnly);
    let expected = AnimationCheckpoint::capture(&app.world, entity)
        .unwrap()
        .to_bytes()
        .unwrap();
    saved.restore(&mut app.world).unwrap();
    tick(&mut app, 0.125, FrameExecution::UpdateOnly);
    assert_eq!(
        AnimationCheckpoint::capture(&app.world, entity)
            .unwrap()
            .to_bytes()
            .unwrap(),
        expected
    );
}

#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the test checks the enable bit a restore writes"
)]
fn world_snapshot_restores_animator_enablement_and_tick_behavior() {
    for mode in [AnimationUpdateMode::Frame, AnimationUpdateMode::Fixed] {
        for enabled in [false, true] {
            let (mut app, entity) = scene(mode);
            tick(&mut app, 0.2, FrameExecution::UpdateOnly);
            assert!(app.world.set_component_enabled::<Animator3D>(entity, enabled));
            let saved = AnimationCheckpoint::capture(&app.world, entity).unwrap();
            let mut saved = AnimationCheckpoint::from_bytes(&saved.to_bytes().unwrap()).unwrap();
            let saved_cursor = cursor(&app, entity);
            assert!(app.world.set_component_enabled::<Animator3D>(entity, !enabled));
            tick(&mut app, 0.1, FrameExecution::UpdateOnly);

            saved.restore(&mut app.world).unwrap();
            assert_eq!(app.world.is_component_enabled::<Animator3D>(entity), enabled);
            close(cursor(&app, entity), saved_cursor);
            tick(&mut app, 0.1, FrameExecution::UpdateOnly);
            close(cursor(&app, entity), saved_cursor + if enabled { 0.1 } else { 0.0 });
        }
    }
}

#[test]
fn fixed_snapshot_preserves_presentation_endpoints_without_advancing_cursors() {
    let (mut app, entity) = scene(AnimationUpdateMode::Fixed);
    tick(&mut app, 0.1, FrameExecution::UpdateOnly);
    tick(&mut app, 0.1, FrameExecution::UpdateOnly);
    let mut saved = AnimationCheckpoint::capture(&app.world, entity).unwrap();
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
    // The restored history is drawn at the current alpha, halfway from 0.1 to 0.2.
    close(drawn(&app, entity), 0.15);
    let cache = app.world.resource::<AnimationEvaluationCache>();
    let history = &cache.entries[&entity].pose_history;
    assert_eq!(history.previous, expected.0);
    assert_eq!(history.current, expected.1);
}

/// The root bone translation the controller outputs draw, along x.
fn drawn(app: &App, entity: Entity) -> f32 {
    app.world.resource::<AnimationControllerOutputCache>().controllers[&entity].pose[0]
        .translation
        .x
}

#[test]
fn switching_to_fixed_draws_the_live_pose_until_the_first_tick() {
    let (mut app, entity) = scene(AnimationUpdateMode::Fixed);
    let mode = |app: &mut App, mode| {
        app.world.get_component_mut::<Animator3D>(entity).unwrap().update_mode = mode;
    };
    mode(&mut app, AnimationUpdateMode::Frame);
    tick(&mut app, 0.25, FrameExecution::UpdateOnly);
    // The frame clock keeps no presentation history to draw.
    mode(&mut app, AnimationUpdateMode::Fixed);
    tick(&mut app, 0.0, FrameExecution::RenderOnly);
    close(drawn(&app, entity), 0.25);
}

#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the test checks the enable bit a restore writes"
)]
fn changed_world_bindings_reject_restore_without_partial_changes() {
    let (mut app, entity) = scene(AnimationUpdateMode::Frame);
    tick(&mut app, 0.25, FrameExecution::UpdateOnly);
    let mut saved = AnimationCheckpoint::capture(&app.world, entity).unwrap();
    tick(&mut app, 0.125, FrameExecution::UpdateOnly);
    let before_pose = app.world.get::<PoseOutput>(entity).unwrap().local_transforms.clone();
    let before_animator = app
        .world
        .get::<Animator3D>(entity)
        .unwrap()
        .capture_state()
        .unwrap()
        .to_bytes()
        .unwrap();
    app.world.remove::<MorphWeights>(entity);
    assert!(app.world.set_component_enabled::<Animator3D>(entity, false));
    assert!(saved.restore(&mut app.world).is_err());
    assert!(!app.world.is_component_enabled::<Animator3D>(entity));
    assert_eq!(
        app.world.get::<PoseOutput>(entity).unwrap().local_transforms,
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

#[test]
fn world_snapshot_validates_and_restores_ragdoll_control() {
    for entering in [false, true] {
        let (mut app, entity) = scene(AnimationUpdateMode::Frame);
        let mut control = crate::ragdoll::RagdollControl::new(0);
        if entering {
            control.enter(0.5).unwrap();
        }
        app.world.insert(entity, control.clone());
        let saved = AnimationCheckpoint::capture(&app.world, entity).unwrap();
        let mut saved = AnimationCheckpoint::from_bytes(&saved.to_bytes().unwrap()).unwrap();

        app.world
            .get_mut::<crate::ragdoll::RagdollControl>(entity)
            .unwrap()
            .enter(1.0)
            .ok();
        saved.restore(&mut app.world).unwrap();
        assert_eq!(
            &*app.world.get::<crate::ragdoll::RagdollControl>(entity).unwrap(),
            &control
        );
    }
}
