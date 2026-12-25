use super::*;
use crate::engine::checkpoints::CHECKPOINT_DOMAIN_3D;
use acacia_animation_core::engine::checkpoints::{capture_pending, install, request_domain, restore_pending};
use acacia_animation_core::{AnimationCheckpoint, AnimationCheckpointError, AnimationCheckpoints};

fn checkpoint_scene() -> (App, Entity) {
    let (mut app, entity) = scene(AnimationUpdateMode::Frame);
    install(&mut app);
    install(&mut app);
    (app, entity)
}

fn request(app: &App, entity: Entity) -> AnimationCheckpoint {
    request_domain(
        &app.world.resource::<AnimationCheckpoints>(),
        entity,
        CHECKPOINT_DOMAIN_3D,
    )
}

fn snapshot(app: &App, entity: Entity) -> Vec<u8> {
    AnimationSnapshot::capture(&app.world, entity)
        .unwrap()
        .to_bytes()
        .unwrap()
}

fn skeleton_pins(app: &App, entity: Entity) -> u32 {
    let skeleton = app.world.get_component::<SkeletonRef>(entity).unwrap().skeleton.clone();
    acacia_loader::engine::handle_ref_count(&skeleton) - 1
}

#[test]
fn a_checkpoint_captures_at_the_update_end_and_restores_before_the_next_update() {
    let (mut app, entity) = checkpoint_scene();
    let checkpoint = request(&app, entity);
    assert_eq!(checkpoint.is_ready(), Ok(false));
    assert_eq!(checkpoint.request_restore(), Err(AnimationCheckpointError::Pending));
    tick(&mut app, 0.0, FrameExecution::RenderOnly);
    assert_eq!(checkpoint.is_ready(), Ok(false));

    tick(&mut app, 0.25, FrameExecution::UpdateOnly);
    assert_eq!(checkpoint.is_ready(), Ok(true));
    let saved = snapshot(&app, entity);
    tick(&mut app, 0.125, FrameExecution::UpdateOnly);
    assert_ne!(snapshot(&app, entity), saved);
    assert_eq!(checkpoint.request_restore(), Ok(()));
    assert_eq!(checkpoint.is_ready(), Ok(false));
    restore_pending(&mut app.world);

    assert_eq!(checkpoint.is_ready(), Ok(true));
    assert_eq!(snapshot(&app, entity), saved);
}

#[test]
fn a_rejected_capture_says_why_and_leaves_nothing_to_restore() {
    let (mut app, entity) = checkpoint_scene();
    app.world.remove::<PoseOutput>(entity);
    let checkpoint = request(&app, entity);
    capture_pending(&mut app.world);

    let rejected = checkpoint.is_ready().unwrap_err();
    assert!(
        matches!(rejected, AnimationCheckpointError::CaptureRejected(_)),
        "{rejected:?}"
    );
    assert_eq!(checkpoint.request_restore(), Err(rejected));
}

#[test]
fn a_rejected_restore_says_why_and_may_be_requested_again() {
    let (mut app, entity) = checkpoint_scene();
    let checkpoint = request(&app, entity);
    capture_pending(&mut app.world);
    app.world.despawn(entity);
    assert_eq!(checkpoint.request_restore(), Ok(()));
    restore_pending(&mut app.world);

    let rejected = checkpoint.is_ready().unwrap_err();
    assert!(
        matches!(rejected, AnimationCheckpointError::RestoreRejected(_)),
        "{rejected:?}"
    );
    assert!(
        rejected
            .to_string()
            .starts_with("animation checkpoint restore was rejected: ")
    );
    assert_eq!(checkpoint.request_restore(), Ok(()));
}

#[test]
fn a_checkpoint_pins_its_skeleton_until_it_or_its_world_is_dropped() {
    let (mut app, entity) = checkpoint_scene();
    let unpinned = skeleton_pins(&app, entity);
    let released = request(&app, entity);
    let kept = request(&app, entity);
    capture_pending(&mut app.world);
    assert_eq!(skeleton_pins(&app, entity), unpinned + 2);

    drop(released);
    assert_eq!(skeleton_pins(&app, entity), unpinned + 1);
    let skeleton = app.world.get_component::<SkeletonRef>(entity).unwrap().skeleton.clone();
    drop(app);

    assert_eq!(acacia_loader::engine::handle_ref_count(&skeleton), 1);
    assert_eq!(kept.is_ready(), Err(AnimationCheckpointError::WorldDropped));
    assert_eq!(kept.request_restore(), Err(AnimationCheckpointError::WorldDropped));
}
