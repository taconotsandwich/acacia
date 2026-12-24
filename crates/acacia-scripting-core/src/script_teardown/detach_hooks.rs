//! What a package keeps for a managed script attachment, ended with it.

use std::panic::resume_unwind;

use acacia_core::Entity;
use acacia_ecs::World;

use super::{preserve_first_panic, with_script_attachment_retiring};
use crate::hook_registry::Registry;
use crate::{ManagedScriptStore, ScriptTypeId};

/// Ends what a package keeps for one script attachment, named by its entity,
/// script type and attachment identity. It may end other entities and their
/// scripts, but must not despawn its own entity: a script can end without its
/// entity, and that despawn would run its callbacks and hooks a second time.
pub type DetachHook = fn(&mut World, Entity, ScriptTypeId, u64);

static HOOKS: Registry<DetachHook> = Registry::new();

pub fn register_detach_hook<Owner: 'static>(hook: DetachHook) {
    HOOKS.register::<Owner>(hook);
}

/// Runs the detach hooks for the live attachment `entity` has of
/// `script_type_id`, if it has one. What ends an attachment calls this after
/// the script's `OnDisable` and `OnDestroy`, and takes the attachment out of
/// [`ManagedScriptStore`] next, so the hooks run once for it. The attachment
/// counts as retiring while they run, so none can detach it again. A hook that
/// panics stops no other hook; the first panic goes on after the last hook.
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
    let mut failure = None;
    with_script_attachment_retiring(world, entity, script_type_id, attachment_identity, |world| {
        for hook in HOOKS.callbacks() {
            preserve_first_panic(&mut failure, || {
                hook(world, entity, script_type_id, attachment_identity)
            });
        }
    });
    if let Some(payload) = failure {
        resume_unwind(payload);
    }
}

/// [`run_detach_hooks`] for every script of `entity`, for what ends them all.
/// A panic of one script's hooks stops those of no other.
pub fn run_entity_detach_hooks(world: &mut World, entity: Entity) {
    let script_types: Vec<_> = world
        .get_resource::<ManagedScriptStore>()
        .map(|store| store.scripts_for_entity(entity).map(|(id, _)| id).collect())
        .unwrap_or_default();
    let mut failure = None;
    for script_type_id in script_types {
        preserve_first_panic(&mut failure, || run_detach_hooks(world, entity, script_type_id));
    }
    if let Some(payload) = failure {
        resume_unwind(payload);
    }
}
