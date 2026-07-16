use super::*;

/// A field map with a single fixed `speed: f32` field for the test script.
pub(crate) fn speed_field_map() -> FieldMapResource {
    speed_field_map_with_aliases(Vec::new())
}

pub(crate) fn speed_field_map_with_aliases(type_aliases: Vec<u64>) -> FieldMapResource {
    FieldMapResource::from_entries(vec![
        acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
            type_id: TYPE_ID.0,
            layout_fingerprint: 0,
            network_schema_id: 0,
            type_aliases,
            blob_size: 4,
            blob_alignment: 4,
            fields: vec![FieldEntry {
                type_tag: 0,
                replication: Default::default(),
                ecs_offset: 0,
                name: "speed".to_string(),
                aliases: vec![],
            }],
            dynamic_fields: Vec::new(),
            default_blob: 12.5f32.to_le_bytes().to_vec(),
            dynamic_defaults: Vec::new(),
        })
        .expect("seal canonical v7 field-map fixture"),
    ])
}

/// Attach a `TestScript` with the given `speed` to a fresh entity and return it.
pub(crate) fn attach_scripted_entity(world: &mut World, gc: FfiGCHandle, speed: &str) -> FfiEntity {
    let entity = acacia_entity_create();
    let mut pending = PendingScriptFields::default();
    pending.scripts.insert(
        "TestScript".to_string(),
        format!("speed = {speed}\n").into_bytes(),
    );
    world.register_component::<PendingScriptFields>("PendingScriptFields");
    world.add_component(acacia_core::Entity::from(entity), pending);
    assert_eq!(acacia_script_attach(entity, TYPE_ID, gc), StatusCode::Ok);
    world.remove_component::<PendingScriptFields>(acacia_core::Entity::from(entity));
    entity
}

pub(crate) fn slot_gc_handle(world: &World, entity: acacia_core::Entity) -> u64 {
    script_entry(world, entity, TYPE_ID).slot().gc_handle
}
