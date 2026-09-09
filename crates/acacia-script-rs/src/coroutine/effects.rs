use alloc::vec::Vec;
use core::mem;

use acacia_core::__private::sync::Mutex;
use acacia_ecs::{ComponentTypeId, Entity, World, WorldAccess};
use acacia_scripting_core::script_commands::{self, CoreCommand, DeferredWorldScope};

use crate::invoke::FrameTiming;
use crate::lifecycle::{apply_state_writes, DeferredStateWrite};
use crate::{NativeScriptRegistry, ScriptCtx};

use super::containment::guard;
use super::pump::{record_fault, CoroutineReport, CoroutineTick};
use super::slot::Request;
use super::{CoroutineFault, CoroutineHandle};

enum Effect {
    Commands(Vec<CoreCommand>, Vec<DeferredStateWrite>),
    Request(DeferredRequest),
}

pub(super) struct DeferredRequest {
    pub entity: Entity,
    pub owner: ComponentTypeId,
    pub handle: CoroutineHandle,
    pub request: Request,
    pub tick: CoroutineTick,
    pub timing: FrameTiming,
}

#[derive(Default)]
pub(super) struct DeferredEffects {
    // Systems require Sync; requests only require Send. Exclusive node access
    // uses get_mut, so no mutex is held while a request runs or drops.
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

    pub fn request(&mut self, request: DeferredRequest) {
        self.effects.get_mut().push(Effect::Request(request));
    }

    pub fn flush(&mut self, world: &mut World, registry: &NativeScriptRegistry) -> CoroutineReport {
        let mut report = CoroutineReport::default();
        for effect in mem::take(self.effects.get_mut()) {
            match effect {
                Effect::Commands(commands, states) => {
                    apply_state_writes(world, states);
                    script_commands::apply_core_commands(world, commands);
                    script_commands::flush_core_commands(world);
                }
                Effect::Request(deferred) => deferred.run(world, registry, &mut report),
            }
        }
        report
    }
}

impl Drop for DeferredEffects {
    fn drop(&mut self) {
        for effect in mem::take(self.effects.get_mut()) {
            if let Effect::Request(request) = effect {
                let handle = request.handle.clone();
                handle.cancel();
                if guard(|| drop(request)).is_err() {
                    handle.fault(CoroutineFault::Panicked);
                }
            }
        }
    }
}

impl DeferredRequest {
    fn run(self, world: &mut World, registry: &NativeScriptRegistry, report: &mut CoroutineReport) {
        let Self {
            entity,
            owner,
            handle,
            mut request,
            tick,
            timing,
        } = self;
        let failed = guard(|| {
            if handle.is_finished() || !world.has_component_by_id(entity, owner) {
                return;
            }
            let seams = registry.seams();
            let mut scope = DeferredWorldScope::enter(world);
            let mut context = ScriptCtx::new(
                entity,
                timing.delta_time,
                timing.fixed_delta_time,
                timing.elapsed,
                WorldAccess::from_shared(scope.world()),
                &seams,
            )
            .for_coroutine(owner);
            assert!(
                request.run(&mut context, tick).is_ready(),
                "a structural request completes at its barrier"
            );
            drop(context);
            scope.commit();
            script_commands::flush_core_commands(world);
        })
        .is_err();
        // Release captures outside the operation's unwind, including cancelled requests.
        let drop_failed = guard(|| drop(request)).is_err();
        if failed || drop_failed {
            handle.fault(CoroutineFault::Panicked);
            record_fault(registry, entity, owner, CoroutineFault::Panicked, report);
        }
    }
}
