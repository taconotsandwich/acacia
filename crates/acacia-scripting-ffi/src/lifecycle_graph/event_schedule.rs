use std::collections::{BTreeMap, HashMap};
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::Arc;

use acacia_app::Time;
use acacia_ecs::{PhaseExecutor, World};
use acacia_script_time::time::TimeSnapshot;
use acacia_scripting_core::ScriptTypeMap;
use acacia_scripting_core::dispatch::ScriptDispatcher;
use acacia_scripting_core::managed_dispatch::{
    DispatchControlBatch, dispatch_controls_unflushed, flush_deferred_controls,
};
use acacia_scripting_core::managed_lifecycle::{
    ManagedLifecycleAccessMode, ManagedLifecycleDescriptor, ManagedLifecycleRegistry,
};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::script_host::ScriptTypeId;
use acacia_scripting_core::script_packet::{DispatchLifecycleEntry, ScriptDispatchControl, ScriptStorageEpoch};

use super::clock::{DispatchClock, engine_clock};
use super::dispatch_scope::with_dispatch_scope;
use super::event::{ManagedLifecycleEvent, ManagedLifecycleEventWave};
use super::event_frame::{ManagedLifecycleEventFrame, ManagedLifecycleEventNode};
use super::event_system::ManagedDeclaredEventSystem;

struct DesiredEventNode {
    id: ManagedLifecycleEventNode,
    execution_order: i32,
    registration_index: u32,
    descriptor: ManagedLifecycleDescriptor,
}

pub(super) fn run_lifecycle_event_graph(world: &mut World, waves: &[ManagedLifecycleEventWave]) -> bool {
    let ambient_deferred = script_commands::is_deferred_for(world);
    let Some(callback) = world
        .get_resource::<ScriptDispatcher>()
        .and_then(|dispatcher| dispatcher.dispatch_packet)
    else {
        return false;
    };
    let (entries, desired) = collect_nodes(world, waves);
    if desired.is_empty() {
        return false;
    }
    let storage_epoch = claim_storage_epoch(world);
    let time = world.get_resource::<Time>().map(|time| TimeSnapshot::from_time(&time));
    world.insert_resource(ManagedLifecycleEventFrame::new(callback, storage_epoch, entries, time));

    let mut executor = build_executor(desired);
    let result = catch_unwind(AssertUnwindSafe(|| {
        executor.initialize(world);
        executor.run(world);
        // The controls the callbacks deferred run world-exclusive and read
        // `Time` itself, so the waves' sets reach it first.
        apply_clock_sets(world);
        with_dispatch_scope(world, flush_deferred_controls);
    }));
    world
        .remove_resource::<ManagedLifecycleEventFrame>()
        .expect("managed lifecycle event frame disappeared");
    if let Err(payload) = result {
        super::run::abort_lifecycle_dispatch(world);
        resume_unwind(payload);
    }
    if !ambient_deferred {
        finish_lifecycle_transition(world);
    }
    true
}

pub(super) fn run_serial_lifecycle_control_graph(world: &mut World, controls: Vec<DispatchControlBatch>) -> bool {
    let mut controls = Some(controls);
    let mut executor = PhaseExecutor::new();
    executor.add_exclusive_system(move |world| {
        let controls = controls.take().expect("managed teardown graph node ran more than once");
        with_dispatch_scope(world, |world| {
            dispatch_controls_unflushed(world, &controls);
        });
    });
    let result = catch_unwind(AssertUnwindSafe(|| {
        executor.initialize(world);
        executor.run(world);
        with_dispatch_scope(world, flush_deferred_controls);
    }));
    if let Err(payload) = result {
        super::run::abort_lifecycle_dispatch(world);
        resume_unwind(payload);
    }
    true
}

fn finish_lifecycle_transition(world: &mut World) {
    let result = catch_unwind(AssertUnwindSafe(|| {
        crate::systems::sequential::flush_script_commands(world);
    }));
    if let Err(payload) = result {
        super::run::abort_lifecycle_dispatch(world);
        resume_unwind(payload);
    }
}

fn collect_nodes(
    world: &World,
    waves: &[ManagedLifecycleEventWave],
) -> (
    HashMap<ManagedLifecycleEventNode, Arc<[DispatchLifecycleEntry]>>,
    Vec<DesiredEventNode>,
) {
    let mut grouped = HashMap::<ManagedLifecycleEventNode, Vec<DispatchLifecycleEntry>>::new();
    for (wave, event) in waves
        .iter()
        .enumerate()
        .flat_map(|(wave, events)| events.events().iter().map(move |event| (wave, event)))
    {
        grouped.entry(event_node(wave, event)).or_default().push(event.entry);
    }

    let types = world.get_resource::<ScriptTypeMap>();
    let descriptors = world.get_resource::<ManagedLifecycleRegistry>();
    let mut desired = grouped
        .keys()
        .copied()
        .map(|id| DesiredEventNode {
            id,
            execution_order: types.as_deref().map_or(0, |map| map.execution_order(id.script_type_id)),
            registration_index: types
                .as_deref()
                .and_then(|map| map.dispatch_registration_index(id.script_type_id))
                .unwrap_or(u32::MAX),
            descriptor: event_descriptor(descriptors.as_deref(), id),
        })
        .collect::<Vec<_>>();
    desired.sort_by_key(|node| {
        (
            node.id.wave,
            node.execution_order,
            node.registration_index,
            control_code(node.id.control),
            node.id.script_type_id.value(),
        )
    });
    let entries = grouped
        .into_iter()
        .map(|(node, entries)| (node, Arc::from(entries)))
        .collect();
    (entries, desired)
}

fn build_executor(desired: Vec<DesiredEventNode>) -> PhaseExecutor {
    let mut executor = PhaseExecutor::new();
    let mut order_groups = BTreeMap::<(usize, i32), String>::new();
    for node in desired {
        let label = order_groups
            .entry((node.id.wave, node.execution_order))
            .or_insert_with(|| event_order_label(node.id.wave, node.execution_order))
            .clone();
        match node.descriptor.access_mode() {
            ManagedLifecycleAccessMode::Declared => executor.add_system_to_set(
                &label,
                Box::new(ManagedDeclaredEventSystem::new(node.id, &node.descriptor)),
            ),
            ManagedLifecycleAccessMode::WorldExclusive => {
                let id = node.id;
                executor.add_exclusive_system_to_set(&label, move |world| run_fallback_event(world, id));
            }
        }
    }
    let labels = order_groups.into_values().collect::<Vec<_>>();
    for pair in labels.windows(2) {
        executor.configure_set_order(&pair[0], &pair[1]);
    }
    executor
}

fn run_fallback_event(world: &mut World, node: ManagedLifecycleEventNode) {
    let (cancelled, entries) = {
        let frame = world.resource::<ManagedLifecycleEventFrame>();
        (frame.is_cancelled(), frame.entries(node).map(<[_]>::to_vec))
    };
    if cancelled || entries.as_deref().is_none_or(<[_]>::is_empty) {
        return;
    }
    let controls = [DispatchControlBatch::Lifecycle {
        control: node.control,
        entries: entries.expect("checked lifecycle event entries"),
    }];
    // As in a phase: a world-exclusive callback reads and writes `Time` itself,
    // so the sets of the declared callbacks before it apply first, and its own
    // become the snapshot of the declared callbacks after it.
    apply_clock_sets(world);
    let result = catch_unwind(AssertUnwindSafe(|| {
        with_dispatch_scope(world, |world| {
            dispatch_controls_unflushed(world, &controls);
        });
    }));
    if let Err(payload) = result {
        world.resource::<ManagedLifecycleEventFrame>().cancel();
        resume_unwind(payload);
    }
    if let Some((scale, paused)) = engine_clock(world)
        && let Some(clock) = world.resource_mut::<ManagedLifecycleEventFrame>().clock_mut()
    {
        clock.set_clock(scale, paused);
    }
    refresh_storage_epoch(world);
}

/// Applies the scale and pause the waves' declared callbacks set so far.
fn apply_clock_sets(world: &mut World) {
    let sets = world
        .resource::<ManagedLifecycleEventFrame>()
        .clock()
        .map(DispatchClock::take_sets);
    if let Some(sets) = sets {
        sets.apply(world);
    }
}

fn claim_storage_epoch(world: &mut World) -> u64 {
    if world.get_resource::<ScriptStorageEpoch>().is_none() {
        world.insert_resource(ScriptStorageEpoch::default());
    }
    world
        .resource_mut::<ScriptStorageEpoch>()
        .claim_for_dispatch()
        .expect("managed lifecycle storage epoch exhausted")
        .value()
}

fn refresh_storage_epoch(world: &mut World) {
    let storage_epoch = claim_storage_epoch(world);
    world
        .resource::<ManagedLifecycleEventFrame>()
        .set_storage_epoch(storage_epoch);
}

fn event_node(wave: usize, event: &ManagedLifecycleEvent) -> ManagedLifecycleEventNode {
    ManagedLifecycleEventNode {
        wave,
        control: event.control,
        script_type_id: ScriptTypeId::from_raw_unchecked(event.entry.script_type_id),
    }
}

fn callback_bit(control: ScriptDispatchControl) -> u16 {
    use acacia_scripting_core::script_host::CallbackMask;
    match control {
        ScriptDispatchControl::Awake => CallbackMask::CB_AWAKE,
        ScriptDispatchControl::Enable => CallbackMask::CB_ON_ENABLE,
        ScriptDispatchControl::Disable => CallbackMask::CB_ON_DISABLE,
        ScriptDispatchControl::Destroy => CallbackMask::CB_DESTROY,
        _ => unreachable!("non-lifecycle control in managed lifecycle event graph"),
    }
}

fn event_descriptor(
    descriptors: Option<&ManagedLifecycleRegistry>,
    id: ManagedLifecycleEventNode,
) -> ManagedLifecycleDescriptor {
    if matches!(
        id.control,
        ScriptDispatchControl::Disable | ScriptDispatchControl::Destroy
    ) {
        return ManagedLifecycleDescriptor::world_exclusive();
    }
    descriptors.map_or_else(ManagedLifecycleDescriptor::world_exclusive, |registry| {
        registry.descriptor_or_fallback(id.script_type_id, callback_bit(id.control))
    })
}

const fn control_code(control: ScriptDispatchControl) -> u16 {
    control as u16
}

fn event_order_label(wave: usize, execution_order: i32) -> String {
    format!("acacia::managed::event::{wave}::order::{execution_order}")
}
