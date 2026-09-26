use acacia_scripting_core::ManagedScriptStore;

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

    for (entity, script_type_id) in &scripts {
        let revisions_before = world.resource::<ManagedScriptStore>().revisions();
        world
            .resource_mut::<ManagedScriptStore>()
            .remove(*entity, *script_type_id);
        acacia_scripting_core::managed_component::remove(world, *entity, *script_type_id);
        crate::systems::remove_indexed_script(world, *entity, *script_type_id, revisions_before);
    }
    crate::systems::clear_script_teardown_state(world);
    scripts.len()
}
