//! The engine side of animation checkpoints: the store both script hosts
//! install, and the update-boundary systems that run what scripts queue.

use acacia_app::App;
use acacia_core::Entity;
use acacia_ecs::{Phase, ScheduleNodeKey, World};

use crate::systems::checkpoints::{Pending, process_pending};
use crate::systems::{AnimationCheckpoint, AnimationCheckpoints};

const RESTORE_SET: &str = "AnimationCheckpointRestore";
const CAPTURE_SET: &str = "AnimationCheckpointCapture";

/// Give `app` the [`AnimationCheckpoints`] a script host's scripts capture
/// into, and the two update-boundary systems that run them: restores early in
/// the update, before scripts and networking see the frame, and captures late,
/// after the animation and every script of the frame. Calling it again changes
/// nothing.
pub fn install(app: &mut App) {
    if app.world.get_resource::<AnimationCheckpoints>().is_none() {
        app.add_resource(AnimationCheckpoints::new());
    }
    let namespace = u64::from_be_bytes(*b"ACANCKPT");
    app.schedule.upsert_exclusive_system(
        Phase::EarlyUpdate,
        ScheduleNodeKey::new(namespace, 0),
        RESTORE_SET,
        restore_pending,
    );
    app.schedule.upsert_exclusive_system(
        Phase::LateUpdate,
        ScheduleNodeKey::new(namespace, 1),
        CAPTURE_SET,
        capture_pending,
    );
    for next in ["script_active_transitions", "net_drain", "script_network_pump"] {
        app.schedule.configure_set_order(Phase::EarlyUpdate, RESTORE_SET, next);
    }
    for previous in [
        "AnimationFrameDemand",
        "AnimationTransformPropagate",
        "acacia::managed::late::finish",
    ] {
        app.schedule
            .configure_set_order(Phase::LateUpdate, previous, CAPTURE_SET);
    }
}

/// Queue a capture of `entity` into `checkpoints` at the end of this update.
pub fn request(checkpoints: &AnimationCheckpoints, entity: Entity) -> AnimationCheckpoint {
    checkpoints.request(entity)
}

/// Run the captures the world's checkpoints have queued.
pub fn capture_pending(world: &mut World) {
    process_pending(world, Pending::Capture);
}

/// Run the restores the world's checkpoints have queued.
pub fn restore_pending(world: &mut World) {
    process_pending(world, Pending::Restore);
}
