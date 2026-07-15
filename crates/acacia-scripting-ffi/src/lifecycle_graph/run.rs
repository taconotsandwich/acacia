use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};

use acacia_ecs::{Phase, World};
use acacia_scripting_core::ffi::world_ptr;
use acacia_scripting_core::managed_dispatch::dispatch_phase;
use acacia_scripting_core::script_host::ScriptTypeId;

use crate::systems::guards::DeferredDispatchGuard;

use super::frame::{prepare_lifecycle_frame, ManagedLifecycleFrame, ManagedLifecycleStage};

pub(crate) fn prepare_update(world: &mut World) {
    prepare_lifecycle_frame(world, Phase::Update);
}

pub(crate) fn prepare_fixed_update(world: &mut World) {
    prepare_lifecycle_frame(world, Phase::FixedUpdate);
}

pub(crate) fn prepare_late_update(world: &mut World) {
    prepare_lifecycle_frame(world, Phase::LateUpdate);
}

pub(crate) fn run_fallback_stage(
    world: &mut World,
    stage: ManagedLifecycleStage,
    script_type_id: ScriptTypeId,
) {
    let (cancelled, entries, delta_seconds) = {
        let frame = world.resource::<ManagedLifecycleFrame>();
        (
            frame.is_cancelled(),
            frame.entries(stage, script_type_id).map(<[_]>::to_vec),
            frame.delta_seconds(),
        )
    };
    if cancelled {
        return;
    }
    let Some(entries) = entries else {
        return;
    };
    if entries.is_empty() {
        return;
    }

    let result = catch_unwind(AssertUnwindSafe(|| {
        let _world_guard = world_ptr::enter_world_ptr(world as *mut World)
            .expect("managed fallback lifecycle could not enter its world context");
        let _deferred = DeferredDispatchGuard::enter();
        dispatch_phase(world, stage.dispatch_phase(), delta_seconds, &entries);
    }));
    if let Err(payload) = result {
        world.resource::<ManagedLifecycleFrame>().cancel();
        resume_unwind(payload);
    }
}

pub(crate) fn mark_started_checkpoint(world: &mut World) {
    let started = world.resource::<ManagedLifecycleFrame>().started().to_vec();
    crate::systems::mark_started(world, &started);
}

pub(crate) fn finish_lifecycle_phase(world: &mut World) {
    crate::systems::sequential::flush_script_commands(world);
}
