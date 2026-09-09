use acacia_ecs::{ComponentTypeId, Disabled, DisabledByParent, Entity, World, WorldAccess};
use acacia_scripting_core::script_commands::{self, DeferredWorldScope};

use crate::invoke::FrameTiming;
use crate::{ScriptCtx, ScriptSeams};

use super::slot::WorldRequestSlot;

pub(super) struct WorldService<'w> {
    pub world: &'w mut World,
}

impl WorldService<'_> {
    pub fn view(&self) -> WorldAccess<'_> {
        WorldAccess::from_shared(self.world)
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
    ) -> bool {
        let mut scope = DeferredWorldScope::enter(self.world);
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
        script_commands::flush_core_commands(self.world);
        serviced
    }
}
