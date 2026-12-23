//! Boot-time construction of the declared parallel nodes.
//!
//! The node *behaviour* lives in the parent module ([`super`]); this one owns
//! only the assembly: widening a script's resolved access with the read-only data
//! the runner itself touches, building one [`DeclaredScriptNode`] per stage, and
//! upserting them into the schedule in the deterministic order the flush barrier
//! then replays.

use alloc::boxed::Box;
use alloc::format;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::any::TypeId;

use acacia_core::__private::collections::HashSet;
use acacia_core::__private::sync::Mutex;

use acacia_app::Time;
use acacia_ecs::{Access, ComponentTypeId, ExecutionPlacement, Phase, Schedule, ScheduleNodeKey, System};
use acacia_script_time::schedule_sets::{
    NATIVE_SCRIPTS_DECLARED_FIXED_SET, NATIVE_SCRIPTS_DECLARED_LATE_SET, NATIVE_SCRIPTS_DECLARED_UPDATE_SET,
};

use crate::lifecycle::NativeScriptStates;
use crate::mask::Callback;
use crate::registry::{NativeScriptRegistry, ScriptTypeEntry};
use crate::schedule::{
    NATIVE_SCRIPT_FIXED_UPDATE_PHASE, NATIVE_SCRIPT_LATE_UPDATE_PHASE, NATIVE_SCRIPT_UPDATE_PHASE,
    declared_script_fixed_update_key, declared_script_late_update_key, declared_script_update_key,
};

use super::{Allowlists, DeclaredScriptNode, DeclaredStage, StartedSet};

/// Build a declared node's [`Access`]: the script's resolved access (declared
/// reads/writes plus the implicit `&mut self` write) widened with the read-only
/// data the runner itself touches - [`Time`], the per-instance lifecycle
/// table it gates on ([`NativeScriptStates`]), and the entity-allocator / structural-allocation reads its liveness and
/// archetype scans need.
///
/// Every widening is a **read**, so it can only serialize this node against a
/// *writer* of that data (always a world-exclusive system, already a barrier),
/// never against another declared reader - parallelism between disjoint declared
/// types is preserved. Each add is guarded against a script that (pathologically)
/// already declared a write to the same id, since [`Access::add_component_read`] /
/// [`Access::add_resource_read`] panic on a read-after-write. For the lifecycle
/// table the guard is vacuous - it is not on the host's script-facing resource
/// allowlist, so no script can declare it - but the shape stays uniform.
pub(crate) fn build_declared_node_access(resolved: &Access) -> Access {
    let mut access = resolved.clone();

    for tid in [TypeId::of::<Time>(), TypeId::of::<NativeScriptStates>()] {
        if !access.resource_writes().contains(&tid) {
            access.add_resource_read(tid);
        }
    }

    let behaviors = ComponentTypeId::of::<crate::behavior::Behaviors>();
    if !access.component_writes().contains(&behaviors) {
        access.add_component_read(behaviors);
    }

    access.add_entity_allocator_read();
    access.add_world_structural_allocation_read();
    access
}

/// Assemble one [`DeclaredScriptNode`] for `stage` from a script entry's parts.
#[allow(clippy::too_many_arguments)]
fn make_node(
    entry: &ScriptTypeEntry,
    stage: DeclaredStage,
    cid: ComponentTypeId,
    access: Access,
    started: StartedSet,
    allowlists: Allowlists,
) -> DeclaredScriptNode {
    let suffix = match stage {
        DeclaredStage::Update => "update",
        DeclaredStage::FixedUpdate => "fixed_update",
        DeclaredStage::LateUpdate => "late_update",
    };
    DeclaredScriptNode {
        name: format!("{}::{suffix}", entry.name().as_str()),
        stage,
        cid,
        access,
        // The enable/disable transitions ride the head of the update pass, so only
        // an update-stage node carries their thunks.
        enable_thunk: match stage {
            DeclaredStage::Update => entry.callback(Callback::OnEnable),
            DeclaredStage::FixedUpdate | DeclaredStage::LateUpdate => None,
        },
        disable_thunk: match stage {
            DeclaredStage::Update => entry.callback(Callback::OnDisable),
            DeclaredStage::FixedUpdate | DeclaredStage::LateUpdate => None,
        },
        start_thunk: entry.callback(Callback::Start),
        update_thunk: entry.callback(Callback::Update),
        tick_thunk: match stage {
            DeclaredStage::Update => None,
            DeclaredStage::FixedUpdate => entry.callback(Callback::FixedUpdate),
            DeclaredStage::LateUpdate => entry.callback(Callback::LateUpdate),
        },
        started,
        allowlists,
        pending: Vec::new(),
        pending_states: Vec::new(),
    }
}

/// One declared node and the place a schedule gives it.
pub(crate) struct DeclaredNodeSlot {
    pub(crate) phase: Phase,
    pub(crate) key: ScheduleNodeKey,
    pub(crate) set: &'static str,
    pub(crate) node: Box<dyn System>,
}

/// Install a per-stage, [`Access`]-carrying schedule node for every *declared*
/// script type, so declared scripts run concurrently over their declared views.
/// Returns the number of nodes installed.
///
/// Undeclared (exclusive) scripts are untouched: the world-exclusive stage runners
/// still drive them, and [`crate::runners`] filters those runners to exclusive
/// types only, so a declared type is never run twice.
///
/// Called at boot wiring, after [`resolve_script_access`](crate::access) has
/// resolved every declared type's access. Idempotent per (type, stage): each node
/// has a stable [`ScheduleNodeKey`] (namespace per stage, keyed by the script's
/// globally-unique type id), so a re-install upserts rather than duplicates.
pub fn install_declared_script_nodes(schedule: &mut Schedule, registry: &NativeScriptRegistry) -> usize {
    let slots = declared_script_nodes(registry, |_| true);
    let installed = slots.len();
    for slot in slots {
        schedule.upsert_boxed_system(slot.phase, slot.key, slot.set, ExecutionPlacement::AnyWorker, slot.node);
    }
    schedule.configure_set_order(
        NATIVE_SCRIPT_FIXED_UPDATE_PHASE,
        NATIVE_SCRIPTS_DECLARED_FIXED_SET,
        "AnimEvaluate",
    );
    schedule.configure_set_order(
        NATIVE_SCRIPT_LATE_UPDATE_PHASE,
        NATIVE_SCRIPTS_DECLARED_LATE_SET,
        "AnimEvaluate",
    );
    installed
}

/// The declared nodes of every *declared* script type, one per stage it runs
/// in, in ascending `(execution_order, script type id)` order - the same key the
/// exclusive runners sort by - which fixes their registration order and hence
/// the deterministic order the flush barrier applies their buffered commands
/// (see the [module docs](super)). `include` picks the script types.
pub(crate) fn declared_script_nodes(
    registry: &NativeScriptRegistry,
    include: impl Fn(&ScriptTypeEntry) -> bool,
) -> Vec<DeclaredNodeSlot> {
    let allowlists = Allowlists::from_registry(registry);

    let mut declared: Vec<&ScriptTypeEntry> = registry
        .iter()
        .filter(|e| e.resolved_access().is_some() && e.component_type_id().is_some() && include(e))
        .collect();
    declared.sort_by_key(|e| (e.execution_order(), e.type_id().value()));

    let mut slots = Vec::new();
    for entry in declared {
        let cid = entry
            .component_type_id()
            .expect("filtered to a registered column above");
        let resolved = entry.resolved_access().expect("filtered to a resolved access above");
        let node_access = build_declared_node_access(resolved);
        let started: StartedSet = Arc::new(Mutex::new(HashSet::new()));

        let has_start = entry.callback(Callback::Start).is_some();
        let has_update = entry.callback(Callback::Update).is_some();
        let has_fixed = entry.callback(Callback::FixedUpdate).is_some();
        let has_late = entry.callback(Callback::LateUpdate).is_some();
        let has_enable = entry.callback(Callback::OnEnable).is_some();
        let has_disable = entry.callback(Callback::OnDisable).is_some();
        let has_application_signal = entry.callback(Callback::OnApplicationQuit).is_some()
            || entry.callback(Callback::OnApplicationFocusGained).is_some()
            || entry.callback(Callback::OnApplicationFocusLost).is_some()
            || entry.callback(Callback::OnApplicationSuspended).is_some()
            || entry.callback(Callback::OnApplicationResumed).is_some()
            || entry.callback(Callback::OnLowMemory).is_some();

        // Update node: for every declared type with ANY tick callback, so a
        // tick-only type still gets its started bookkeeping advanced, or an
        // enable/disable callback, whose transitions only this pass fires, or an
        // application callback, which fires only on started instances
        // (mirrors `collect_update_plan`'s `needs_update_pass` inclusion).
        if has_start || has_update || has_fixed || has_late || has_enable || has_disable || has_application_signal {
            let node = make_node(
                entry,
                DeclaredStage::Update,
                cid,
                node_access.clone(),
                started.clone(),
                allowlists.clone(),
            );
            slots.push(DeclaredNodeSlot {
                phase: NATIVE_SCRIPT_UPDATE_PHASE,
                key: declared_script_update_key(entry.type_id().value()),
                set: NATIVE_SCRIPTS_DECLARED_UPDATE_SET,
                node: Box::new(node),
            });
        }

        if has_fixed {
            let node = make_node(
                entry,
                DeclaredStage::FixedUpdate,
                cid,
                node_access.clone(),
                started.clone(),
                allowlists.clone(),
            );
            slots.push(DeclaredNodeSlot {
                phase: NATIVE_SCRIPT_FIXED_UPDATE_PHASE,
                key: declared_script_fixed_update_key(entry.type_id().value()),
                set: NATIVE_SCRIPTS_DECLARED_FIXED_SET,
                node: Box::new(node),
            });
        }

        if has_late {
            let node = make_node(
                entry,
                DeclaredStage::LateUpdate,
                cid,
                node_access,
                started,
                allowlists.clone(),
            );
            slots.push(DeclaredNodeSlot {
                phase: NATIVE_SCRIPT_LATE_UPDATE_PHASE,
                key: declared_script_late_update_key(entry.type_id().value()),
                set: NATIVE_SCRIPTS_DECLARED_LATE_SET,
                node: Box::new(node),
            });
        }
    }
    slots
}
