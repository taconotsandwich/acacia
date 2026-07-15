use acacia_scripting_core::field_map::{
    seal_script_layout_fingerprint, FieldBlobEntry, FieldEntry, FieldMapResource, DYNAMIC_TAG_I32,
};
use acacia_scripting_core::{CallbackMask, ScriptTypeId, ScriptTypeMap};

use super::*;

fn fixed_i32_entry(type_id: u64, field_name: &str) -> FieldBlobEntry {
    seal_script_layout_fingerprint(FieldBlobEntry {
        type_id,
        layout_fingerprint: 0,
        network_schema_id: 0,
        type_aliases: Vec::new(),
        blob_size: 4,
        blob_alignment: 4,
        fields: vec![FieldEntry {
            type_tag: DYNAMIC_TAG_I32,
            replication: Default::default(),
            ecs_offset: 0,
            name: field_name.to_owned(),
            aliases: Vec::new(),
        }],
        dynamic_fields: Vec::new(),
        default_blob: vec![0; 4],
        dynamic_defaults: Vec::new(),
    })
    .unwrap()
}

#[test]
fn failed_storage_preflight_does_not_mutate_active_metadata() {
    let first = fixed_i32_entry(1, "First");
    let second = fixed_i32_entry(2, "Second");
    let mut script_types = ScriptTypeMap::new();
    script_types.register(
        ScriptTypeId(first.type_id),
        "Game.First".to_owned(),
        first.layout_fingerprint,
        CallbackMask::NONE,
    );
    script_types.register(
        ScriptTypeId(second.type_id),
        "Game.Second".to_owned(),
        second.layout_fingerprint,
        CallbackMask::NONE,
    );
    script_types.register_field_blob(ScriptTypeId(second.type_id), 8, 8, 8);

    let registrations = vec![
        (
            ScriptTypeId(first.type_id),
            "Game.First".to_owned(),
            first.layout_fingerprint,
        ),
        (
            ScriptTypeId(second.type_id),
            "Game.Second".to_owned(),
            second.layout_fingerprint,
        ),
    ];
    let field_map = FieldMapResource::from_entries(vec![first, second]);
    let mut world = acacia_ecs::World::new();
    world.insert_resource(script_types);

    assert!(prepare_registration_storage(&world, &registrations, &field_map).is_err());
    let script_types = world.resource::<ScriptTypeMap>();
    assert_eq!(script_types.field_blob_size(ScriptTypeId(1)), 0);
    assert_eq!(script_types.field_blob_alignment(ScriptTypeId(1)), 1);
    assert_eq!(script_types.user_field_size(ScriptTypeId(1)), 0);
    assert_eq!(script_types.field_blob_size(ScriptTypeId(2)), 8);
    assert_eq!(script_types.field_blob_alignment(ScriptTypeId(2)), 8);
    assert_eq!(script_types.user_field_size(ScriptTypeId(2)), 8);
}
