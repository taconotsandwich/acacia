use super::*;

/// A field map with a single fixed `speed: f32` field for the test script.
pub(crate) fn speed_field_map() -> FieldMapResource {
    FieldMapResource::from_entries(vec![
        acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
            type_id: TYPE_ID.0,
            layout_fingerprint: 0,
            network_schema_id: 0,
            blob_size: 4,
            blob_alignment: 4,
            fields: vec![FieldEntry {
                former_names: Vec::new(),
                type_tag: 0,
                replication: Default::default(),
                ecs_offset: 0,
                name: "speed".to_string(),
            }],
            dynamic_fields: Vec::new(),
            default_blob: 12.5f32.to_le_bytes().to_vec(),
            dynamic_defaults: Vec::new(),
        })
        .expect("seal canonical v1 field-map fixture"),
    ])
}

/// Attach a `TestScript` with the given `speed` to a fresh entity and return it.
pub(crate) fn attach_scripted_entity(world: &mut World, gc: FfiGCHandle, speed: &str) -> FfiEntity {
    let entity = cross_world(world, (|| acacia_entity_create()) as fn() -> _);
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_fields(
        "TestScript".to_string(),
        authored_fields(&format!("speed = {speed}\n")),
    );
    PendingScriptFields::register(world);
    world.add_component(acacia_core::Entity::from(entity), pending);
    assert_eq!(
        cross_world(world, || acacia_script_attach(entity, TYPE_ID, gc)),
        StatusCode::Ok
    );
    world.remove_component::<PendingScriptFields>(acacia_core::Entity::from(entity));
    entity
}

pub(crate) fn slot_gc_handle(world: &World, entity: acacia_core::Entity) -> u64 {
    script_entry(world, entity, TYPE_ID).slot().gc_handle
}
