use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

use acacia_app::Time;
use acacia_ecs::{Phase, World};
use acacia_scripting_core::managed_dispatch::{
    abort_deferred_controls, dispatch_phase_unflushed, flush_deferred_controls,
};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::script_host::ScriptTypeId;
use acacia_scripting_core::script_packet::ScriptStorageEpoch;

use super::dispatch_scope::with_dispatch_scope;
use super::frame::{ClockSets, ManagedLifecycleFrame, ManagedLifecycleStage, prepare_lifecycle_frame};

pub(crate) fn prepare_update(world: &mut World) {
    prepare_lifecycle_frame(world, Phase::Update);
}

pub(crate) fn prepare_fixed_update(world: &mut World) {
    prepare_lifecycle_frame(world, Phase::FixedUpdate);
}

pub(crate) fn prepare_late_update(world: &mut World) {
    prepare_lifecycle_frame(world, Phase::LateUpdate);
}

pub(crate) fn run_fallback_stage(world: &mut World, stage: ManagedLifecycleStage, script_type_id: ScriptTypeId) {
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

    // A world-exclusive callback reads and writes `Time` itself, so the sets of
    // the declared callbacks before it apply first, and its own become the
    // phase's snapshot for the declared callbacks after it. No clock tick lies
    // between, so the next frame still runs at the last set.
    apply_clock_sets(world);
    let result = catch_unwind(AssertUnwindSafe(|| {
        with_dispatch_scope(world, |world| {
            dispatch_phase_unflushed(world, stage.dispatch_phase(), delta_seconds, &entries);
        });
    }));
    if let Err(payload) = result {
        world.resource::<ManagedLifecycleFrame>().cancel();
        resume_unwind(payload);
    }
    let clock = world
        .get_resource::<Time>()
        .map(|time| (time.time_scale(), time.paused()));
    if let Some((scale, paused)) = clock {
        world.resource_mut::<ManagedLifecycleFrame>().set_clock(scale, paused);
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
    apply_clock_sets(world);
}

pub(crate) fn abort_lifecycle_dispatch(world: &mut World) {
    abort_deferred_controls(world);
    script_commands::abort_core_commands(world);
    let _ = crate::domain_commands::take_domain_commands();
    if let Some(frame) = world.get_resource::<ManagedLifecycleFrame>() {
        frame.take_clock_sets();
    }
}

/// Applies the scale and pause the phase's declared callbacks set, so the
/// next frame runs at them.
fn apply_clock_sets(world: &mut World) {
    let sets = world.resource::<ManagedLifecycleFrame>().take_clock_sets();
    if sets == ClockSets::default() {
        return;
    }
    let Some(time) = world.get_resource_mut::<Time>() else {
        return;
    };
    if let Some(paused) = sets.paused {
        time.set_paused(paused);
    }
    if let Some(scale) = sets.scale
        && let Err(error) = time.set_scale(scale)
    {
        tracing::warn!(%error, "a managed callback's time scale was not applied");
    }
}

fn refresh_storage_epoch(world: &mut World) {
    let storage_epoch = world
        .resource_mut::<ScriptStorageEpoch>()
        .claim_for_dispatch()
        .expect("managed lifecycle storage epoch exhausted")
        .value();
    world
        .resource::<ManagedLifecycleFrame>()
        .set_storage_epoch(storage_epoch);
}
