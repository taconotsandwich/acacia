fn add_script_field_blob(
    world: &mut World,
    entity: acacia_core::Entity,
    script_type_id: ScriptTypeId,
    bytes: &[u8],
    align: usize,
) {
    world.resource_mut::<ScriptTypeMap>().register_field_blob(
        script_type_id,
        bytes.len(),
        align,
        bytes.len(),
    );
    let slot = *world
        .resource_mut::<ManagedScriptStore>()
        .remove(entity, script_type_id)
        .expect("managed script storage must already exist")
        .slot();
    world
        .resource_mut::<ManagedScriptStore>()
        .insert(
            entity,
            script_type_id,
            ManagedScriptEntry::new(slot, bytes.to_vec()),
            bytes.len(),
        )
        .expect("managed script field storage must attach");
    bind_script_attachments(world, [(entity, script_type_id)]);
}
