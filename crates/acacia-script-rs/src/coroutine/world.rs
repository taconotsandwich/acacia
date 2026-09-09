use alloc::vec::Vec;
use core::mem;

use acacia_ecs::{Access, ComponentTypeId, Disabled, DisabledByParent, Entity, World, WorldAccess};
use acacia_scripting_core::script_commands::{self, CoreCommand, DeferredWorldScope};

use crate::invoke::{DeferredScope, FrameTiming};
use crate::lifecycle::{apply_state_writes, DeclaredToggleScope, DeferredStateWrite};
use crate::mask::Callback;
use crate::{ScriptCtx, ScriptSeams};

use super::slot::WorldRequestSlot;

pub(super) enum WorldService<'w> {
    Exclusive(&'w mut World),
    Declared {
        world: WorldAccess<'w>,
        access: &'w Access,
        name: &'w str,
        pending: &'w mut DeferredEffects,
    },
}

#[derive(Default)]
pub(super) struct DeferredEffects {
    commands: Vec<CoreCommand>,
    states: Vec<DeferredStateWrite>,
}

impl DeferredEffects {
    pub fn flush(&mut self, world: &mut World) {
        apply_state_writes(world, mem::take(&mut self.states));
        script_commands::apply_core_commands(world, mem::take(&mut self.commands));
        script_commands::flush_core_commands(world);
    }
}

pub(super) enum ServiceProgress {
    Idle,
    Serviced,
    Barrier,
}

impl WorldService<'_> {
    pub fn view(&self) -> WorldAccess<'_> {
        match self {
            Self::Exclusive(world) => WorldAccess::from_shared(world),
            Self::Declared { world, .. } => *world,
        }
    }

    pub fn is_active(&self, entity: Entity) -> bool {
        let world = self.view();
        world.is_alive(entity)
            && !world.has_component_by_id(entity, ComponentTypeId::of::<Disabled>())
            && !world
                .get_component::<DisabledByParent>(entity)
                .is_some_and(|gate| gate.0)
    }

    pub fn service(
        &mut self,
        entity: Entity,
        owner: ComponentTypeId,
        slot: &WorldRequestSlot,
        timing: FrameTiming,
        seams: &ScriptSeams,
    ) -> ServiceProgress {
        let (serviced, barrier) = match self {
            Self::Exclusive(world) => {
                let mut scope = DeferredWorldScope::enter(world);
                let mut context = ScriptCtx::new(
                    entity,
                    timing.delta_time,
                    timing.fixed_delta_time,
                    timing.elapsed,
                    WorldAccess::from_shared(scope.world()),
                    seams,
                )
                .for_coroutine(owner);
                let serviced = slot.service(&mut context);
                drop(context);
                scope.commit();
                script_commands::flush_core_commands(world);
                (serviced, false)
            }
            Self::Declared {
                world,
                access,
                name,
                pending,
            } => {
                let scope = DeferredScope::enter_without_write_access_cell(*world);
                let toggles = DeclaredToggleScope::enter();
                let mut context = ScriptCtx::new_declared(
                    entity,
                    timing.delta_time,
                    timing.fixed_delta_time,
                    timing.elapsed,
                    *world,
                    access,
                    seams,
                    name,
                    Callback::Update,
                )
                .for_coroutine(owner);
                let serviced = slot.service(&mut context);
                drop(context);
                let commands = scope.commit_and_take();
                let states = toggles.commit_and_take();
                let barrier = !commands.is_empty() || !states.is_empty();
                pending.commands.extend(commands);
                pending.states.extend(states);
                (serviced, barrier)
            }
        };
        if barrier {
            ServiceProgress::Barrier
        } else if serviced {
            ServiceProgress::Serviced
        } else {
            ServiceProgress::Idle
        }
    }
}
