use std::collections::BTreeMap;

use acacia_app::App;
use acacia_ecs::{ExecutionPlacement, Phase, Resource, ScheduleNodeKey, World};
use acacia_script_time::schedule_sets::{
    NATIVE_SCRIPTS_DECLARED_FIXED_SET, NATIVE_SCRIPTS_DECLARED_LATE_SET, NATIVE_SCRIPTS_DECLARED_UPDATE_SET,
    NATIVE_SCRIPTS_FIXED_UPDATE_SET, NATIVE_SCRIPTS_LATE_UPDATE_SET, NATIVE_SCRIPTS_UPDATE_SET,
};
use acacia_scripting_core::ScriptTypeMap;
use acacia_scripting_core::managed_lifecycle::{
    ManagedLifecycleAccessMode, ManagedLifecycleDescriptor, ManagedLifecycleRegistry,
};
use acacia_scripting_core::script_host::{CallbackMask, ScriptTypeId};

use super::frame::ManagedLifecycleStage;
use super::run::{
    finish_lifecycle_phase, mark_started_checkpoint, prepare_fixed_update, prepare_late_update, prepare_update,
    run_fallback_stage,
};
use super::system::ManagedDeclaredSystem;
use super::target::LifecycleGraphTarget;

const ORDER_PREFIX: &str = "acacia::managed::";
const PREPARE_UPDATE: &str = "acacia::managed::update::prepare";
const START_CHECKPOINT: &str = "acacia::managed::update::start-checkpoint";
const FINISH_UPDATE: &str = "acacia::managed::update::finish";
const PREPARE_FIXED: &str = "acacia::managed::fixed::prepare";
const INPUT_FIXED: &str = "acacia::managed::fixed::input";
const FIXED_WAITS: &str = "acacia::managed::fixed::waits";
const FINISH_FIXED: &str = "acacia::managed::fixed::finish";
const PREPARE_LATE: &str = "acacia::managed::late::prepare";
const FINISH_LATE: &str = "acacia::managed::late::finish";
const NET_VALIDATE: &str = "net_validate";
const NET_REPLICATION_EMIT: &str = "net_replication_emit";
const BASE_NODE_NAMESPACE: u64 = 0x4143_4d47_4241_5345;
const TYPE_NODE_NAMESPACE: u64 = 0x4143_4d47_5459_5045;

#[derive(Default)]
pub(crate) struct ManagedLifecycleGraphState {
    installed: Vec<(Phase, ScheduleNodeKey)>,
    type_revision: u64,
    descriptor_revision: u64,
}

impl Resource for ManagedLifecycleGraphState {}

#[derive(Clone)]
struct DesiredNode {
    stage: ManagedLifecycleStage,
    script_type_id: ScriptTypeId,
    execution_order: i32,
    registration_index: usize,
    descriptor: ManagedLifecycleDescriptor,
}

pub fn reconcile_managed_lifecycle_graph(app: &mut App) {
    reconcile_lifecycle_graph(&mut app.world, &mut app.schedule);
}

/// Whether the scripts or their descriptors changed since the graph was last
/// reconciled into a target.
#[cfg(any(test, feature = "test-fixtures"))]
pub(crate) fn lifecycle_graph_is_stale(world: &World) -> bool {
    let state = world.get_resource::<ManagedLifecycleGraphState>();
    state.is_none_or(|state| {
        state.type_revision != type_revision(world) || state.descriptor_revision != descriptor_revision(world)
    })
}

fn type_revision(world: &World) -> u64 {
    world
        .get_resource::<ScriptTypeMap>()
        .map_or(0, |types| types.dispatch_revision())
}

fn descriptor_revision(world: &World) -> u64 {
    world
        .get_resource::<ManagedLifecycleRegistry>()
        .map_or(0, |registry| registry.revision())
}

/// Install the graph of the scripts `world` has registered into `target`,
/// replacing the nodes and ordering the last reconcile installed there.
pub(crate) fn reconcile_lifecycle_graph(world: &mut World, target: &mut impl LifecycleGraphTarget) {
    let desired = desired_nodes(world);
    let type_revision = type_revision(world);
    let descriptor_revision = descriptor_revision(world);
    if world.get_resource::<ManagedLifecycleGraphState>().is_none() {
        world.insert_resource(ManagedLifecycleGraphState::default());
    }
    let mut state = world.resource_mut::<ManagedLifecycleGraphState>();

    for (phase, key) in state.installed.drain(..) {
        target.remove(phase, key);
    }
    for phase in [Phase::Update, Phase::FixedUpdate, Phase::LateUpdate] {
        target.clear_order_with_prefix(phase, ORDER_PREFIX);
    }

    install_base_nodes(target, &mut state);
    let groups = install_type_nodes(target, &mut state, desired);
    configure_update_order(target, &groups);
    // The input step and the waits for the next fixed step read the fixed tick
    // the script clock has just advanced, and run before the frame's fixed
    // updates are prepared, so a script they destroy or disable is not
    // dispatched on this step.
    let mut before_fixed_waits = acacia_script_time::time::SCRIPT_FIXED_TIME_SET;
    if crate::systems::sequential::has_fixed_step_hooks() {
        target.order(Phase::FixedUpdate, before_fixed_waits, INPUT_FIXED);
        before_fixed_waits = INPUT_FIXED;
    }
    target.order(Phase::FixedUpdate, before_fixed_waits, FIXED_WAITS);
    target.order(Phase::FixedUpdate, FIXED_WAITS, PREPARE_FIXED);
    configure_tick_order(
        target,
        Phase::FixedUpdate,
        PREPARE_FIXED,
        FINISH_FIXED,
        groups.get(&ManagedLifecycleStage::FixedUpdate),
    );
    configure_tick_order(
        target,
        Phase::LateUpdate,
        PREPARE_LATE,
        FINISH_LATE,
        groups.get(&ManagedLifecycleStage::LateUpdate),
    );
    // Validation sees the components that a managed late update wrote, and the emission sends the
    // script fields that it wrote, both in the same frame.
    for consumer in [NET_VALIDATE, NET_REPLICATION_EMIT] {
        target.order(Phase::LateUpdate, FINISH_LATE, consumer);
    }
    target.order(Phase::FixedUpdate, FINISH_FIXED, "AnimEvaluate");
    target.order(Phase::LateUpdate, FINISH_LATE, "AnimEvaluate");
    // Managed scripts finish before native Rust scripts run, in every phase and
    // over both native arms (the world-exclusive stage runner and the group of
    // declared-access parallel nodes). Without these the cross-language order is
    // whatever schedule insertion order happens to be, and it flips as soon as the
    // node removal above re-registers the managed nodes behind an already-installed
    // native one. A native set is absent whenever no native script is wired; an edge
    // whose endpoint names no registered set is dropped, as for the physics-gated
    // collision sets above. The edges are re-added here on every reconcile because
    // the wipe above retains only constraints with *neither* endpoint under the
    // managed prefix, so an edge out of a managed set survives nowhere else.
    for (phase, finish, exclusive_set, declared_set) in [
        (
            Phase::Update,
            FINISH_UPDATE,
            NATIVE_SCRIPTS_UPDATE_SET,
            NATIVE_SCRIPTS_DECLARED_UPDATE_SET,
        ),
        (
            Phase::FixedUpdate,
            FINISH_FIXED,
            NATIVE_SCRIPTS_FIXED_UPDATE_SET,
            NATIVE_SCRIPTS_DECLARED_FIXED_SET,
        ),
        (
            Phase::LateUpdate,
            FINISH_LATE,
            NATIVE_SCRIPTS_LATE_UPDATE_SET,
            NATIVE_SCRIPTS_DECLARED_LATE_SET,
        ),
    ] {
        target.order(phase, finish, exclusive_set);
        target.order(phase, finish, declared_set);
    }

    state.type_revision = type_revision;
    state.descriptor_revision = descriptor_revision;
}

fn desired_nodes(world: &World) -> Vec<DesiredNode> {
    let Some(types) = world.get_resource::<ScriptTypeMap>() else {
        return Vec::new();
    };
    let descriptors = world.get_resource::<ManagedLifecycleRegistry>();
    let stages = [
        ManagedLifecycleStage::Start,
        ManagedLifecycleStage::Update,
        ManagedLifecycleStage::FixedUpdate,
        ManagedLifecycleStage::LateUpdate,
    ];
    let mut desired = Vec::new();
    for (registration_index, &script_type_id) in types.iter_script_types().enumerate() {
        let mask = types.callback_mask(script_type_id).unwrap_or(CallbackMask::ALL);
        for stage in stages {
            if !mask.has(stage.callback_bit()) {
                continue;
            }
            let descriptor = descriptors
                .as_deref()
                .map_or_else(ManagedLifecycleDescriptor::world_exclusive, |registry| {
                    registry.descriptor_or_fallback(script_type_id, stage.callback_bit())
                });
            desired.push(DesiredNode {
                stage,
                script_type_id,
                execution_order: types.execution_order(script_type_id),
                registration_index,
                descriptor,
            });
        }
    }
    desired.sort_by_key(|node| (node.stage.code(), node.execution_order, node.registration_index));
    desired
}

fn install_base_nodes(target: &mut impl LifecycleGraphTarget, state: &mut ManagedLifecycleGraphState) {
    let base = [
        (Phase::Update, 1, PREPARE_UPDATE, prepare_update as fn(&mut World)),
        (Phase::Update, 2, START_CHECKPOINT, mark_started_checkpoint),
        (Phase::Update, 3, FINISH_UPDATE, finish_lifecycle_phase),
        (Phase::FixedUpdate, 4, PREPARE_FIXED, prepare_fixed_update),
        (Phase::FixedUpdate, 5, FINISH_FIXED, finish_lifecycle_phase),
        (Phase::LateUpdate, 6, PREPARE_LATE, prepare_late_update),
        (Phase::LateUpdate, 7, FINISH_LATE, finish_lifecycle_phase),
        (
            Phase::FixedUpdate,
            9,
            FIXED_WAITS,
            crate::systems::sequential::script_fixed_update_waits,
        ),
    ];
    for (phase, value, label, system) in base {
        let key = ScheduleNodeKey::new(BASE_NODE_NAMESPACE, value);
        target.upsert_exclusive(phase, key, label, system);
        state.installed.push((phase, key));
    }
    if crate::systems::sequential::has_fixed_step_hooks() {
        let key = ScheduleNodeKey::new(BASE_NODE_NAMESPACE, 8);
        target.upsert_exclusive(
            Phase::FixedUpdate,
            key,
            INPUT_FIXED,
            crate::systems::sequential::script_input_fixed_step,
        );
        state.installed.push((Phase::FixedUpdate, key));
    }
}

fn install_type_nodes(
    target: &mut impl LifecycleGraphTarget,
    state: &mut ManagedLifecycleGraphState,
    desired: Vec<DesiredNode>,
) -> BTreeMap<ManagedLifecycleStage, Vec<String>> {
    let mut groups = BTreeMap::<ManagedLifecycleStage, Vec<String>>::new();
    for node in desired {
        let label = order_label(node.stage, node.execution_order);
        let stage_groups = groups.entry(node.stage).or_default();
        if stage_groups.last() != Some(&label) {
            stage_groups.push(label.clone());
        }
        let key = ScheduleNodeKey::new(TYPE_NODE_NAMESPACE ^ node.stage.code(), node.script_type_id.value());
        match node.descriptor.access_mode() {
            ManagedLifecycleAccessMode::Declared => {
                target.upsert_boxed(
                    node.stage.phase(),
                    key,
                    &label,
                    ExecutionPlacement::AnyWorker,
                    Box::new(ManagedDeclaredSystem::new(
                        node.script_type_id,
                        node.stage,
                        &node.descriptor,
                    )),
                );
            }
            ManagedLifecycleAccessMode::WorldExclusive => {
                let stage = node.stage;
                let type_id = node.script_type_id;
                target.upsert_exclusive(node.stage.phase(), key, &label, move |world| {
                    run_fallback_stage(world, stage, type_id)
                });
            }
        }
        state.installed.push((node.stage.phase(), key));
    }
    groups
}

fn configure_update_order(
    target: &mut impl LifecycleGraphTarget,
    groups: &BTreeMap<ManagedLifecycleStage, Vec<String>>,
) {
    let starts = groups
        .get(&ManagedLifecycleStage::Start)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let updates = groups
        .get(&ManagedLifecycleStage::Update)
        .map(Vec::as_slice)
        .unwrap_or_default();
    configure_chain(target, Phase::Update, PREPARE_UPDATE, starts, START_CHECKPOINT);
    configure_chain(target, Phase::Update, START_CHECKPOINT, updates, FINISH_UPDATE);
}

fn configure_tick_order(
    target: &mut impl LifecycleGraphTarget,
    phase: Phase,
    prepare: &str,
    finish: &str,
    groups: Option<&Vec<String>>,
) {
    configure_chain(
        target,
        phase,
        prepare,
        groups.map(Vec::as_slice).unwrap_or_default(),
        finish,
    );
}

fn configure_chain(target: &mut impl LifecycleGraphTarget, phase: Phase, start: &str, groups: &[String], end: &str) {
    let mut previous = start;
    for group in groups {
        target.order(phase, previous, group);
        previous = group;
    }
    target.order(phase, previous, end);
}

fn order_label(stage: ManagedLifecycleStage, execution_order: i32) -> String {
    format!("{ORDER_PREFIX}{:?}::order::{execution_order}", stage)
}
