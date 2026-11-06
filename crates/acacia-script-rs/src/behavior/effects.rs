use super::containment::guard;
use super::pump::{BehaviorReport, record_fault};
use super::{BehaviorFault, BehaviorHandle, BehaviorInput, Behaviors};
use crate::invoke::FrameTiming;
use crate::lifecycle::{DeferredStateWrite, apply_state_writes};
use crate::{NativeScriptRegistry, ScriptCtx};
use acacia_core::__private::sync::Mutex;
use acacia_ecs::{ComponentTypeId, Entity, World, WorldAccess};
use acacia_scripting_core::script_commands::{self, CoreCommand, DeferredWorldScope};
use alloc::vec::Vec;
use core::mem;

enum Effect {
    Commands(Vec<CoreCommand>, Vec<DeferredStateWrite>),
    Request(DeferredInstantiation),
}
pub(super) struct DeferredInstantiation {
    pub entity: Entity,
    pub owner: ComponentTypeId,
    pub handle: BehaviorHandle,
    pub prototype: Entity,
    pub timing: FrameTiming,
}
#[derive(Default)]
pub(super) struct DeferredEffects {
    effects: Mutex<Vec<Effect>>,
}
impl DeferredEffects {
    pub fn commands(
        &mut self,
        commands: Vec<CoreCommand>,
        states: Vec<DeferredStateWrite>,
    ) -> bool {
        let barrier = !commands.is_empty() || !states.is_empty();
        if barrier {
            self.effects
                .get_mut()
                .push(Effect::Commands(commands, states));
        }
        barrier
    }
    pub fn request(&mut self, request: DeferredInstantiation) {
        self.effects.get_mut().push(Effect::Request(request));
    }
    pub fn flush(&mut self, world: &mut World, registry: &NativeScriptRegistry) -> BehaviorReport {
        let mut report = BehaviorReport::default();
        for effect in mem::take(self.effects.get_mut()) {
            match effect {
                Effect::Commands(commands, states) => {
                    apply_state_writes(world, &registry.seams(), states);
                    script_commands::apply_core_commands(world, commands);
                    script_commands::flush_core_commands(world);
                }
                Effect::Request(request) => request.run(world, registry, &mut report),
            }
        }
        report
    }
}
impl Drop for DeferredEffects {
    fn drop(&mut self) {
        for effect in mem::take(self.effects.get_mut()) {
            if let Effect::Request(request) = effect {
                request.handle.cancel();
            }
        }
    }
}
impl DeferredInstantiation {
    fn run(self, world: &mut World, registry: &NativeScriptRegistry, report: &mut BehaviorReport) {
        if self.handle.is_finished() || !world.has_component_by_id(self.entity, self.owner) {
            return;
        }
        let outcome = guard(|| {
            let seams = registry.seams();
            let mut scope = DeferredWorldScope::enter(world);
            let mut context = ScriptCtx::new(
                self.entity,
                self.timing.delta_time,
                self.timing.fixed_delta_time,
                self.timing.elapsed,
                WorldAccess::from_shared(scope.world()),
                &seams,
            )
            .for_behavior(self.owner);
            let result = context.instantiate(self.prototype);
            drop(context);
            scope.commit();
            script_commands::flush_core_commands(world);
            if let Some(store) = world.get_component::<Behaviors>(self.entity) {
                store.deliver(
                    self.owner,
                    &self.handle,
                    BehaviorInput {
                        instantiated: Some(result),
                    },
                );
            }
        });
        if outcome.is_err() {
            self.handle.fault(BehaviorFault::Panicked);
            record_fault(
                registry,
                self.entity,
                self.owner,
                BehaviorFault::Panicked,
                report,
            );
        }
    }
}
