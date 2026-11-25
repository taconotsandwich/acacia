use std::collections::BTreeMap;

use acacia_app::App;
use acacia_ecs::{ExecutionPlacement, Phase, Resource, ScheduleNodeKey};
use acacia_scripting_core::ScriptTypeMap;
use acacia_scripting_core::managed_lifecycle::{
    ManagedLifecycleAccessMode, ManagedLifecycleDescriptor, ManagedLifecycleRegistry,
};
use acacia_scripting_core::schedule_sets::{
    NATIVE_SCRIPTS_DECLARED_FIXED_SET, NATIVE_SCRIPTS_DECLARED_LATE_SET,
    NATIVE_SCRIPTS_DECLARED_UPDATE_SET, NATIVE_SCRIPTS_FIXED_UPDATE_SET,
    NATIVE_SCRIPTS_LATE_UPDATE_SET, NATIVE_SCRIPTS_UPDATE_SET,
};
use acacia_scripting_core::script_host::{CallbackMask, ScriptTypeId};

use super::frame::ManagedLifecycleStage;
use super::run::{
    finish_lifecycle_phase, mark_started_checkpoint, prepare_fixed_update, prepare_late_update,
    prepare_update, run_fallback_stage,
};
use super::system::ManagedDeclaredSystem;

const ORDER_PREFIX: &str = "acacia::managed::";
const PREPARE_UPDATE: &str = "acacia::managed::update::prepare";
const START_CHECKPOINT: &str = "acacia::managed::update::start-checkpoint";
const FINISH_UPDATE: &str = "acacia::managed::update::finish";
const PREPARE_FIXED: &str = "acacia::managed::fixed::prepare";
const INPUT_FIXED: &str = "acacia::managed::fixed::input";
const FINISH_FIXED: &str = "acacia::managed::fixed::finish";
const PREPARE_LATE: &str = "acacia::managed::late::prepare";
const FINISH_LATE: &str = "acacia::managed::late::finish";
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
    let desired = desired_nodes(&app.world);
    let type_revision = app
        .world
        .get_resource::<ScriptTypeMap>()
        .map_or(0, |types| types.dispatch_revision());
    let descriptor_revision = app
        .world
        .get_resource::<ManagedLifecycleRegistry>()
        .map_or(0, |registry| registry.revision());
    let mut state = app
        .world
        .remove_resource::<ManagedLifecycleGraphState>()
        .unwrap_or_default();

    for (phase, key) in state.installed.drain(..) {
        app.schedule.remove_node(phase, key);
    }
    for phase in [Phase::Update, Phase::FixedUpdate, Phase::LateUpdate] {
        app.schedule
            .clear_set_ordering_with_prefix(phase, ORDER_PREFIX);
    }

    install_base_nodes(app, &mut state);
    let groups = install_type_nodes(app, &mut state, desired);
    configure_update_order(app, &groups);
    app.schedule.configure_set_order(
        Phase::FixedUpdate,
        acacia_scripting_core::time::SCRIPT_FIXED_TIME_SET,
        PREPARE_FIXED,
    );
    // The input step reads the fixed tick the script clock has just advanced,
    // and runs before the frame's fixed updates are prepared, so a script its
    // handlers destroy or disable is not dispatched on this step.
    if crate::systems::sequential::has_fixed_step_hooks() {
        for (before, after) in [
            (
                acacia_scripting_core::time::SCRIPT_FIXED_TIME_SET,
                INPUT_FIXED,
            ),
            (INPUT_FIXED, PREPARE_FIXED),
        ] {
            app.schedule
                .configure_set_order(Phase::FixedUpdate, before, after);
        }
    }
    configure_tick_order(
        app,
        Phase::FixedUpdate,
        PREPARE_FIXED,
        FINISH_FIXED,
        groups.get(&ManagedLifecycleStage::FixedUpdate),
    );
    configure_tick_order(
        app,
        Phase::LateUpdate,
        PREPARE_LATE,
        FINISH_LATE,
        groups.get(&ManagedLifecycleStage::LateUpdate),
    );
    app.schedule
        .configure_set_order(Phase::FixedUpdate, FINISH_FIXED, "ScriptCollisionEvents3D");
    app.schedule
        .configure_set_order(Phase::FixedUpdate, FINISH_FIXED, "ScriptCollisionEvents2D");
    app.schedule
        .configure_set_order(Phase::LateUpdate, FINISH_LATE, NET_REPLICATION_EMIT);
    app.schedule
        .configure_set_order(Phase::FixedUpdate, FINISH_FIXED, "AnimEvaluate");
    app.schedule
        .configure_set_order(Phase::LateUpdate, FINISH_LATE, "AnimEvaluate");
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
        app.schedule
            .configure_set_order(phase, finish, exclusive_set);
        app.schedule
            .configure_set_order(phase, finish, declared_set);
    }

    state.type_revision = type_revision;
    state.descriptor_revision = descriptor_revision;
    app.world.insert_resource(state);
}

fn desired_nodes(world: &acacia_ecs::World) -> Vec<DesiredNode> {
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
        let mask = types
            .callback_mask(script_type_id)
            .unwrap_or(CallbackMask::ALL);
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
    desired.sort_by_key(|node| {
        (
            node.stage.code(),
            node.execution_order,
            node.registration_index,
        )
    });
    desired
}

fn install_base_nodes(app: &mut App, state: &mut ManagedLifecycleGraphState) {
    let base = [
        (
            Phase::Update,
            1,
            PREPARE_UPDATE,
            prepare_update as fn(&mut acacia_ecs::World),
        ),
        (Phase::Update, 2, START_CHECKPOINT, mark_started_checkpoint),
        (Phase::Update, 3, FINISH_UPDATE, finish_lifecycle_phase),
        (Phase::FixedUpdate, 4, PREPARE_FIXED, prepare_fixed_update),
        (Phase::FixedUpdate, 5, FINISH_FIXED, finish_lifecycle_phase),
        (Phase::LateUpdate, 6, PREPARE_LATE, prepare_late_update),
        (Phase::LateUpdate, 7, FINISH_LATE, finish_lifecycle_phase),
    ];
    for (phase, value, label, system) in base {
        let key = ScheduleNodeKey::new(BASE_NODE_NAMESPACE, value);
        app.schedule
            .upsert_exclusive_system(phase, key, label, system);
        state.installed.push((phase, key));
    }
    if crate::systems::sequential::has_fixed_step_hooks() {
        let key = ScheduleNodeKey::new(BASE_NODE_NAMESPACE, 8);
        app.schedule.upsert_exclusive_system(
            Phase::FixedUpdate,
            key,
            INPUT_FIXED,
            crate::systems::sequential::script_input_fixed_step,
        );
        state.installed.push((Phase::FixedUpdate, key));
    }
}

fn install_type_nodes(
    app: &mut App,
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
        let key = ScheduleNodeKey::new(
            TYPE_NODE_NAMESPACE ^ node.stage.code(),
            node.script_type_id.0,
        );
        match node.descriptor.access_mode() {
            ManagedLifecycleAccessMode::Declared => {
                app.schedule.upsert_boxed_system(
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
                app.schedule.upsert_exclusive_system(
                    node.stage.phase(),
                    key,
                    &label,
                    move |world| run_fallback_stage(world, stage, type_id),
                );
            }
        }
        state.installed.push((node.stage.phase(), key));
    }
    groups
}

fn configure_update_order(app: &mut App, groups: &BTreeMap<ManagedLifecycleStage, Vec<String>>) {
    let starts = groups
        .get(&ManagedLifecycleStage::Start)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let updates = groups
        .get(&ManagedLifecycleStage::Update)
        .map(Vec::as_slice)
        .unwrap_or_default();
    configure_chain(app, Phase::Update, PREPARE_UPDATE, starts, START_CHECKPOINT);
    configure_chain(app, Phase::Update, START_CHECKPOINT, updates, FINISH_UPDATE);
}

fn configure_tick_order(
    app: &mut App,
    phase: Phase,
    prepare: &str,
    finish: &str,
    groups: Option<&Vec<String>>,
) {
    configure_chain(
        app,
        phase,
        prepare,
        groups.map(Vec::as_slice).unwrap_or_default(),
        finish,
    );
}

fn configure_chain(app: &mut App, phase: Phase, start: &str, groups: &[String], end: &str) {
    let mut previous = start;
    for group in groups {
        app.schedule.configure_set_order(phase, previous, group);
        previous = group;
    }
    app.schedule.configure_set_order(phase, previous, end);
}

fn order_label(stage: ManagedLifecycleStage, execution_order: i32) -> String {
    format!("{ORDER_PREFIX}{:?}::order::{execution_order}", stage)
}
