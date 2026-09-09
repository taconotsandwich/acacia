use alloc::sync::Arc;

use acacia_ecs::{Phase, Schedule, ScheduleNodeKey};
use acacia_scripting_core::schedule_sets::{
    NATIVE_SCRIPTS_APPLICATION_SIGNAL_SET, NATIVE_SCRIPTS_DECLARED_FIXED_SET,
    NATIVE_SCRIPTS_DECLARED_UPDATE_SET, NATIVE_SCRIPTS_FIXED_UPDATE_SET, NATIVE_SCRIPTS_UPDATE_SET,
};

use crate::NativeScriptRegistry;

use super::{pump_coroutines, CoroutinePhase};

const NAMESPACE: u64 = u64::from_be_bytes(*b"ACRSCRTN");
const COROUTINES: &str = "acacia_native_coroutines";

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
        let registry = registry.clone();
        schedule.upsert_exclusive_system(
            phase,
            ScheduleNodeKey::new(NAMESPACE, coroutine_phase as u64),
            COROUTINES,
            move |world| {
                let report = pump_coroutines(world, &registry, coroutine_phase);
                #[cfg(feature = "std")]
                for failure in report.failures {
                    eprintln!(
                        "acacia-script-rs: coroutine owned by script `{}` on {:?}: {:?}",
                        failure.script, failure.entity, failure.fault
                    );
                }
                #[cfg(not(feature = "std"))]
                let _ = report;
            },
        );
        for predecessor in predecessors {
            schedule.configure_set_order(phase, predecessor, COROUTINES);
        }
    }
}
