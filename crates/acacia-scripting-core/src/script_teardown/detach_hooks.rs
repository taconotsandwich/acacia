//! What a package keeps for a managed script attachment, ended with it.

use acacia_core::Entity;
use acacia_ecs::World;

use crate::hook_registry::Registry;
use crate::{ManagedScriptStore, ScriptTypeId};

/// Ends what a package keeps for one script attachment, named by its entity,
/// script type and attachment identity.
pub type DetachHook = fn(&mut World, Entity, ScriptTypeId, u64);

static HOOKS: Registry<DetachHook> = Registry::new();

pub fn register_detach_hook<Owner: 'static>(hook: DetachHook) {
    HOOKS.register::<Owner>(hook);
}

/// Runs the detach hooks for the live attachment `entity` has of
/// `script_type_id`, if it has one. What ends an attachment calls this after
/// the script's `OnDisable` and `OnDestroy`, and takes the attachment out of
/// [`ManagedScriptStore`] next, so the hooks run once for it.
pub fn run_detach_hooks(world: &mut World, entity: Entity, script_type_id: ScriptTypeId) {
    let attachment = world.get_resource::<ManagedScriptStore>().and_then(|store| {
        store
            .get(entity, script_type_id)
            .filter(|entry| entry.slot().gc_handle != 0)
            .map(|entry| entry.attachment_identity())
    });
    let Some(attachment_identity) = attachment else {
        return;
    };
    for hook in HOOKS.callbacks() {
        hook(world, entity, script_type_id, attachment_identity);
    }
}
