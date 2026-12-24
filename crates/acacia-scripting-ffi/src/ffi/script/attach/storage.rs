use std::panic::resume_unwind;

use acacia_scripting_core::ManagedScriptStore;
use acacia_scripting_core::script_teardown::{preserve_first_panic, run_detach_hooks};

/// Drops every managed script without its callbacks, for a session whose host
/// takes no call any more. The detach hooks run, since what they end is native.
pub fn discard_all_managed_script_storage(world: &mut acacia_ecs::World) -> usize {
    let scripts = world
        .get_resource::<ManagedScriptStore>()
        .map(|store| {
            store
                .iter()
                .map(|(entity, script_type_id, _)| (entity, script_type_id))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    let mut failure = None;
    for (entity, script_type_id) in &scripts {
        preserve_first_panic(&mut failure, || run_detach_hooks(world, *entity, *script_type_id));
        let revisions_before = world.resource::<ManagedScriptStore>().revisions();
        world
            .resource_mut::<ManagedScriptStore>()
            .remove(*entity, *script_type_id);
        acacia_scripting_core::managed_component::remove(world, *entity, *script_type_id);
        crate::systems::remove_indexed_script(world, *entity, *script_type_id, revisions_before);
    }
    crate::systems::clear_script_teardown_state(world);
    if let Some(payload) = failure {
        resume_unwind(payload);
    }
    scripts.len()
}
