use alloc::sync::Arc;

use acacia_core::RemovalPolicy;
use acacia_ecs::world::ComponentHook;
use acacia_ecs::{Component, ComponentTypeId, World};

use super::Coroutines;

pub(crate) fn install_owner(world: &mut World, owner: ComponentTypeId) {
    // A required component exists before callbacks, including while add hooks
    // are deferred by a structural transaction. Cloning it starts empty.
    world.component_registry_mut().add_required::<Coroutines>(
        owner,
        Coroutines::name(),
        RemovalPolicy::Prevent,
    );
    world.on_remove(
        owner,
        ComponentHook {
            label: "cancel native script coroutines",
            callback: Arc::new(move |world, entity| {
                if let Some(store) = world.get_component::<Coroutines>(entity) {
                    store.cancel_owner(owner);
                }
            }),
        },
    );
}

#[cfg(test)]
#[path = "../tests/coroutine/lifecycle.rs"]
mod tests;
