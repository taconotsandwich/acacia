use super::effects::{DeferredEffects, DeferredInstantiation};
use super::store::BehaviorTask;
use super::{BehaviorFault, BehaviorInput, BehaviorPredicate, BehaviorStep, BehaviorThunk, WaitCondition};
use crate::invoke::{DeferredScope, FrameTiming};
use crate::lifecycle::DeclaredToggleScope;
use crate::{ctx::ScriptCtx, ctx::ScriptSeams, mask::Callback};
use acacia_ecs::{Access, ComponentTypeId, Entity, World, WorldAccess};
use acacia_scripting_core::script_commands::{self, DeferredWorldScope};

pub(super) enum WorldService<'w> {
    Exclusive(&'w mut World),
    Declared {
        world: WorldAccess<'w>,
        access: &'w Access,
        name: &'w str,
        pending: &'w mut DeferredEffects,
    },
}
impl WorldService<'_> {
    pub fn view(&self) -> WorldAccess<'_> {
        match self {
            Self::Exclusive(world) => WorldAccess::from_shared(world),
            Self::Declared { world, .. } => *world,
        }
    }
    pub fn is_active(&self, entity: Entity) -> bool {
        self.view().is_active_in_hierarchy(entity)
    }
    pub fn resume(
        &mut self,
        entity: Entity,
        task: &mut BehaviorTask,
        thunk: BehaviorThunk,
        timing: FrameTiming,
        seams: &ScriptSeams,
    ) -> Result<(BehaviorStep, bool), BehaviorFault> {
        let input = core::mem::take(&mut task.input);
        match self {
            Self::Exclusive(world) => {
                let mut scope = DeferredWorldScope::enter(world);
                let step = invoke(
                    WorldAccess::from_shared(scope.world()),
                    None,
                    entity,
                    task.owner,
                    thunk,
                    input,
                    timing,
                    seams,
                );
                // A faulted step's commands roll back; its toggles still land,
                // and their transition callbacks keep their own commands.
                if step.is_ok() {
                    scope.commit();
                } else {
                    drop(scope);
                }
                crate::transitions::land_pending_enables(world, seams, timing);
                let step = step?;
                script_commands::flush_core_commands(world);
                Ok((step, false))
            }
            Self::Declared {
                world,
                access,
                name,
                pending,
            } => {
                let scope = DeferredScope::enter_without_write_access_cell(*world);
                let toggles = DeclaredToggleScope::enter();
                let step = invoke(
                    *world,
                    Some((access, name)),
                    entity,
                    task.owner,
                    thunk,
                    input,
                    timing,
                    seams,
                )?;
                let commands = scope.commit_and_take();
                let states = toggles.commit_and_take();
                Ok((step, pending.commands(commands, states)))
            }
        }
    }
    pub fn check_predicate(
        &self,
        entity: Entity,
        owner: ComponentTypeId,
        predicate: &BehaviorPredicate,
        timing: FrameTiming,
        seams: &ScriptSeams,
    ) -> Result<bool, BehaviorFault> {
        let (world, declared) = match self {
            Self::Exclusive(world) => (WorldAccess::from_shared(world), None),
            Self::Declared {
                world, access, name, ..
            } => (*world, Some((*access, *name))),
        };
        let instance = if declared.is_some() {
            world.component_row_by_id(entity, owner)
        } else {
            world.component_row_by_id_unasserted(entity, owner)
        }
        .ok_or(BehaviorFault::MissingImplementation)?;
        let value = instance.any().ok_or(BehaviorFault::MissingImplementation)?;
        let context = match declared {
            None => ScriptCtx::new(
                entity,
                timing.delta_time,
                timing.fixed_delta_time,
                timing.elapsed,
                world,
                seams,
            ),
            Some((access, name)) => ScriptCtx::new_declared(
                entity,
                timing.delta_time,
                timing.fixed_delta_time,
                timing.elapsed,
                world,
                access,
                seams,
                name,
                Callback::Update,
            ),
        }
        .with_unscaled_timing(timing.unscaled_delta_time, timing.unscaled_elapsed)
        .for_behavior(owner);
        predicate.check(value, &context)
    }
    pub fn instantiate(
        &mut self,
        entity: Entity,
        task: &mut BehaviorTask,
        prototype: Entity,
        timing: FrameTiming,
        seams: &ScriptSeams,
    ) {
        match self {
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
                .with_unscaled_timing(timing.unscaled_delta_time, timing.unscaled_elapsed)
                .for_behavior(task.owner);
                let result = context.instantiate(prototype);
                drop(context);
                scope.commit();
                script_commands::flush_core_commands(world);
                task.input = BehaviorInput {
                    instantiated: Some(result),
                };
                task.ready = true;
            }
            Self::Declared { pending, .. } => {
                pending.request(DeferredInstantiation {
                    entity,
                    owner: task.owner,
                    handle: task.handle.clone(),
                    prototype,
                    timing,
                });
                task.ready = false;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn invoke(
    world: WorldAccess<'_>,
    declared: Option<(&Access, &str)>,
    entity: Entity,
    owner: ComponentTypeId,
    thunk: BehaviorThunk,
    input: BehaviorInput,
    timing: FrameTiming,
    seams: &ScriptSeams,
) -> Result<BehaviorStep, BehaviorFault> {
    let mut instance = if declared.is_some() {
        world.component_row_mut_by_id(entity, owner)
    } else {
        world.component_row_mut_by_id_unasserted(entity, owner)
    }
    .ok_or(BehaviorFault::MissingImplementation)?;
    let value = instance.any_mut().ok_or(BehaviorFault::MissingImplementation)?;
    let mut context = match declared {
        None => ScriptCtx::new(
            entity,
            timing.delta_time,
            timing.fixed_delta_time,
            timing.elapsed,
            world,
            seams,
        ),
        Some((access, name)) => ScriptCtx::new_declared(
            entity,
            timing.delta_time,
            timing.fixed_delta_time,
            timing.elapsed,
            world,
            access,
            seams,
            name,
            Callback::Update,
        ),
    }
    .with_unscaled_timing(timing.unscaled_delta_time, timing.unscaled_elapsed)
    .for_behavior(owner);
    let step = thunk(value, &mut context, input).map_err(|_| BehaviorFault::Panicked)?;
    if let BehaviorStep::Wait(WaitCondition::Seconds(seconds)) = step
        && (!seconds.is_finite() || seconds < 0.0)
    {
        return Err(BehaviorFault::InvalidWait);
    }
    Ok(step)
}
