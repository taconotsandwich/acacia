use super::*;

pub(crate) fn fixed_i32_field_map_entry(name: &str, field_name: &str) -> FieldBlobEntry {
    acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
        type_id: xxhash_rust::xxh64::xxh64(name.as_bytes(), 0),
        layout_fingerprint: 0,
        network_schema_id: 0,
        blob_size: 4,
        blob_alignment: 4,
        fields: vec![FieldEntry {
            former_names: Vec::new(),
            type_tag: DYNAMIC_TAG_I32,
            replication: Default::default(),
            ecs_offset: 0,
            name: field_name.to_owned(),
        }],
        dynamic_fields: Vec::new(),
        default_blob: vec![0; 4],
        dynamic_defaults: Vec::new(),
    })
    .expect("seal transactional registration fixture")
}

pub(crate) fn load_staged_registration_set(
    entries: &[FieldBlobEntry],
    names: &[&str],
) -> StatusCode {
    assert_eq!(entries.len(), names.len());
    assert_eq!(acacia_script_registration_begin(), StatusCode::Ok);
    for (entry, name) in entries.iter().zip(names) {
        assert_eq!(
            register_type_with_metadata(
                FfiScriptTypeId(entry.type_id),
                name,
                entry.layout_fingerprint,
            ),
            StatusCode::Ok
        );
    }
    let behaviors = entries
        .iter()
        .zip(names)
        .map(|(entry, name)| (*name, entry.type_id))
        .collect::<Vec<_>>();
    let path = write_field_map(entries, &behaviors);
    let status = call_field_map_load(&path);
    remove_field_map_pair(&path);
    status
}

pub(crate) fn insert_registration_test_script(
    world: &mut World,
    type_id: ScriptTypeId,
    gc_handle: u64,
) -> acacia_core::Entity {
    let entity = world.spawn();
    let entity_bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
    let slot = ScriptSlot::new(GCHandle(gc_handle), entity_bits, CallbackMask::NONE);
    world
        .resource_mut::<ManagedScriptStore>()
        .insert(
            entity,
            type_id,
            ManagedScriptEntry::new(slot, vec![0; 4]),
            4,
        )
        .expect("registration test script storage");
    acacia_scripting_core::managed_component::attach(world, entity, type_id, true);
    entity
}
