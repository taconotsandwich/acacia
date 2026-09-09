use alloc::boxed::Box;
use alloc::sync::Arc;

use acacia_ecs::{ExecutionPlacement, Phase, Schedule, ScheduleNodeKey};
use acacia_scripting_core::schedule_sets::{
    NATIVE_SCRIPTS_APPLICATION_SIGNAL_SET, NATIVE_SCRIPTS_DECLARED_FIXED_SET,
    NATIVE_SCRIPTS_DECLARED_UPDATE_SET, NATIVE_SCRIPTS_FIXED_UPDATE_SET, NATIVE_SCRIPTS_UPDATE_SET,
};

use crate::NativeScriptRegistry;

use super::batch;
use super::pump::run_exclusive;
use super::system::{declared_entries, log_failures, CoroutineSystem};
use super::CoroutinePhase;

const NAMESPACE: u64 = u64::from_be_bytes(*b"ACRSCRTN");
const COROUTINES: &str = "acacia_native_coroutines";
const PREPARE: &str = "acacia_prepare_coroutines";
const DECLARED: &str = "acacia_declared_coroutines";

pub fn install_coroutine_systems(schedule: &mut Schedule, registry: Arc<NativeScriptRegistry>) {
    for (phase, coroutine_phase, predecessors) in [
        (
            Phase::Update,
            CoroutinePhase::Update,
            &[
                NATIVE_SCRIPTS_UPDATE_SET,
                NATIVE_SCRIPTS_DECLARED_UPDATE_SET,
            ][..],
        ),
        (
            Phase::FixedUpdate,
            CoroutinePhase::FixedUpdate,
            &[
                NATIVE_SCRIPTS_FIXED_UPDATE_SET,
                NATIVE_SCRIPTS_DECLARED_FIXED_SET,
            ][..],
        ),
        (
            Phase::PostRender,
            CoroutinePhase::EndOfFrame,
            &[NATIVE_SCRIPTS_APPLICATION_SIGNAL_SET][..],
        ),
    ] {
        let prepared_registry = registry.clone();
        schedule.upsert_exclusive_system(
            phase,
            ScheduleNodeKey::new(NAMESPACE, coroutine_phase as u64),
            PREPARE,
            move |world| batch::prepare(world, &prepared_registry, coroutine_phase),
        );
        for entry in declared_entries(&registry) {
            schedule.upsert_boxed_system(
                phase,
                ScheduleNodeKey::new(NAMESPACE + 1 + coroutine_phase as u64, entry.type_id().0),
                DECLARED,
                ExecutionPlacement::AnyWorker,
                Box::new(CoroutineSystem::new(entry, registry.clone())),
            );
        }
        let exclusive_registry = registry.clone();
        schedule.upsert_exclusive_system(
            phase,
            ScheduleNodeKey::new(NAMESPACE, 3 + coroutine_phase as u64),
            COROUTINES,
            move |world| log_failures(run_exclusive(world, &exclusive_registry)),
        );
        for predecessor in predecessors {
            schedule.configure_set_order(phase, predecessor, PREPARE);
        }
        schedule.configure_set_order(phase, PREPARE, DECLARED);
        schedule.configure_set_order(phase, DECLARED, COROUTINES);
        schedule.configure_set_order(phase, PREPARE, COROUTINES);
    }
}
