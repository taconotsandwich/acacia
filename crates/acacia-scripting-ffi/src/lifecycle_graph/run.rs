use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};

use acacia_ecs::{Phase, World};
use acacia_scripting_core::managed_dispatch::{
    abort_deferred_controls, dispatch_phase_unflushed, flush_deferred_controls,
};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::script_host::ScriptTypeId;
use acacia_scripting_core::script_packet::ScriptStorageEpoch;

use super::dispatch_scope::with_dispatch_scope;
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
        with_dispatch_scope(world, |world| {
            dispatch_phase_unflushed(world, stage.dispatch_phase(), delta_seconds, &entries);
        });
    }));
    if let Err(payload) = result {
        world.resource::<ManagedLifecycleFrame>().cancel();
        resume_unwind(payload);
    }
    refresh_storage_epoch(world);
}

pub(crate) fn mark_started_checkpoint(world: &mut World) {
    let started = world.resource::<ManagedLifecycleFrame>().started().to_vec();
    crate::systems::mark_started(world, &started);
}

pub(crate) fn finish_lifecycle_phase(world: &mut World) {
    with_dispatch_scope(world, flush_deferred_controls);
    crate::systems::sequential::flush_script_commands(world);
}

pub(crate) fn abort_lifecycle_dispatch(world: &mut World) {
    abort_deferred_controls(world);
    let _ = script_commands::take_commands();
    let _ = crate::domain_commands::take_domain_commands();
    script_commands::clear_world_commands();
}

fn refresh_storage_epoch(world: &mut World) {
    let storage_epoch = world
        .resource_mut::<ScriptStorageEpoch>()
        .claim_for_dispatch()
        .expect("managed lifecycle storage epoch exhausted")
        .get();
    world
        .resource::<ManagedLifecycleFrame>()
        .set_storage_epoch(storage_epoch);
}
