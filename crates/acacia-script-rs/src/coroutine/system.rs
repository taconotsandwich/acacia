use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::any::TypeId;

use acacia_ecs::{Access, ComponentTypeId, Disabled, DisabledByParent, System, World, WorldAccess};

use crate::registry::ScriptTypeEntry;
use crate::{NativeScriptRegistry, ScriptTypeId};

use super::batch::{self, CoroutineBatch};
use super::effects::DeferredEffects;
use super::pump::{run_tasks, CoroutineReport};
use super::world::WorldService;

pub(super) fn declared_entries(registry: &NativeScriptRegistry) -> Vec<&ScriptTypeEntry> {
    let mut entries: Vec<_> = registry
        .iter()
        .filter(|entry| entry.resolved_access().is_some() && entry.component_type_id().is_some())
        .collect();
    entries.sort_by_key(|entry| (entry.execution_order(), entry.type_id().0));
    entries
}

pub(super) fn node_access(entry: &ScriptTypeEntry) -> Access {
    let mut access = crate::parallel::build_declared_node_access(
        entry.resolved_access().expect("declared script"),
        ComponentTypeId::of::<Disabled>(),
        ComponentTypeId::of::<DisabledByParent>(),
    );
    access.add_resource_read(TypeId::of::<CoroutineBatch>());
    access
}

pub(super) fn run_declared(
    world: WorldAccess<'_>,
    registry: &NativeScriptRegistry,
    entry: &ScriptTypeEntry,
    access: &Access,
    pending: &mut DeferredEffects,
) -> CoroutineReport {
    let (tick, tasks) = batch::take(world, entry.component_type_id());
    run_tasks(
        &mut WorldService::Declared {
            world,
            access,
            name: entry.name().as_str(),
            pending,
        },
        registry,
        tasks,
        tick,
    )
}

pub(super) struct CoroutineSystem {
    name: String,
    script: ScriptTypeId,
    registry: Arc<NativeScriptRegistry>,
    access: Access,
    pending: DeferredEffects,
}

impl CoroutineSystem {
    pub fn new(entry: &ScriptTypeEntry, registry: Arc<NativeScriptRegistry>) -> Self {
        Self {
            name: alloc::format!("{}::coroutines", entry.name().as_str()),
            script: entry.type_id(),
            registry,
            access: node_access(entry),
            pending: DeferredEffects::default(),
        }
    }
}

impl System for CoroutineSystem {
    fn name(&self) -> &str {
        &self.name
    }
    fn access(&self) -> &Access {
        &self.access
    }
    fn initialize(&mut self, _world: &mut World) {}

    fn run_shared(&mut self, world: WorldAccess<'_>) {
        let entry = self.registry.get(self.script).expect("installed script");
        log_failures(run_declared(
            world,
            &self.registry,
            entry,
            &self.access,
            &mut self.pending,
        ));
    }

    fn flush_commands(&mut self, world: &mut World) -> bool {
        log_failures(self.pending.flush(world, &self.registry));
        false
    }
}

pub(super) fn log_failures(report: CoroutineReport) {
    #[cfg(feature = "std")]
    for failure in report.failures {
        eprintln!(
            "acacia-script-rs: coroutine owned by script `{}` on {:?}: {:?}",
            failure.script, failure.entity, failure.fault
        );
    }
    #[cfg(not(feature = "std"))]
    let _ = report;
}
