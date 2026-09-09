use core::future::Future;

use acacia_ecs::{Component, Entity};
use acacia_scripting_core::StatusCode;

use crate::ScriptCtx;

use super::slot::{WorldRequest, WorldRequestSlot};
use super::CoroutineHandle;

/// Owned coroutine capabilities; all world borrows belong to the servicing pump.
#[derive(Clone)]
pub struct CoroutineContext {
    pub(super) entity: Entity,
    pub(super) slot: WorldRequestSlot,
}

impl CoroutineContext {
    pub fn entity(&self) -> Entity {
        self.entity
    }

    /// Run with a fresh scoped context and return only owned data across the await.
    /// The owning script's access declaration also governs this closure.
    pub fn with_world<R: Send + 'static>(
        &self,
        operation: impl FnOnce(&mut ScriptCtx<'_>) -> R + Send + 'static,
    ) -> WorldRequest<R> {
        self.slot.request(operation)
    }

    pub fn get<C: Component + Clone>(&self, entity: Entity) -> WorldRequest<Option<C>> {
        self.with_world(move |context| context.get_on::<C>(entity).map(|value| value.clone()))
    }

    /// Replace an existing component's value. Missing components stay absent.
    pub fn set<C: Component>(&self, entity: Entity, value: C) -> WorldRequest<bool> {
        self.with_world(move |context| {
            let Some(target) = context.get_on_mut::<C>(entity) else {
                return false;
            };
            *target = value;
            true
        })
    }

    /// A declared coroutine reserves and materializes the entity at the command
    /// barrier, then receives the result at its next eligible phase boundary.
    pub fn instantiate(&self, prototype: Entity) -> WorldRequest<Result<Entity, StatusCode>> {
        self.slot
            .exclusive_request(move |context| context.instantiate(prototype))
    }

    pub fn destroy(&self, entity: Entity) -> WorldRequest<()> {
        self.with_world(move |context| context.destroy(entity))
    }

    /// Admit an independent child at the next pump boundary. Cancelling this
    /// task does not cancel the child; removing their owner cancels both.
    pub fn spawn_coroutine<F: Future<Output = ()> + Send + 'static>(
        &self,
        build: impl FnOnce(CoroutineContext) -> F + Send + 'static,
    ) -> WorldRequest<CoroutineHandle> {
        self.with_world(move |context| context.spawn_coroutine(build))
    }
}

#[cfg(test)]
#[path = "../tests/coroutine/facade.rs"]
mod tests;
