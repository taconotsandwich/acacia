use acacia_script_fields::field_map::{
    DYNAMIC_TAG_I32, FieldBlobEntry, FieldEntry, FieldMapResource, reflection::seal_script_layout_fingerprint,
};
use acacia_scripting_core::{CallbackMask, ScriptTypeId, ScriptTypeMap};

use super::*;

fn fixed_i32_entry(type_id: u64, field_name: &str) -> FieldBlobEntry {
    seal_script_layout_fingerprint(FieldBlobEntry {
        type_id,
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
    .unwrap()
}

#[test]
fn failed_storage_preflight_does_not_mutate_active_metadata() {
    let first = fixed_i32_entry(1, "First");
    let second = fixed_i32_entry(2, "Second");
    let mut script_types = ScriptTypeMap::new();
    script_types.register(
        ScriptTypeId::from_raw_unchecked(first.type_id),
        "Game.First".to_owned(),
        first.layout_fingerprint,
        CallbackMask::NONE,
    );
    script_types.register(
        ScriptTypeId::from_raw_unchecked(second.type_id),
        "Game.Second".to_owned(),
        second.layout_fingerprint,
        CallbackMask::NONE,
    );
    script_types.register_field_blob(ScriptTypeId::from_raw_unchecked(second.type_id), 8, 8, 8);

    let registrations = vec![
        (
            ScriptTypeId::from_raw_unchecked(first.type_id),
            "Game.First".to_owned(),
            first.layout_fingerprint,
        ),
        (
            ScriptTypeId::from_raw_unchecked(second.type_id),
            "Game.Second".to_owned(),
            second.layout_fingerprint,
        ),
    ];
    let field_map = FieldMapResource::from_entries(vec![first, second]);
    let mut world = acacia_ecs::World::new();
    world.insert_resource(script_types);

    assert!(prepare_registration_storage(&world, &registrations, &field_map).is_err());
    let script_types = world.resource::<ScriptTypeMap>();
    assert_eq!(script_types.field_blob_size(ScriptTypeId::from_raw_unchecked(1)), 0);
    assert_eq!(
        script_types.field_blob_alignment(ScriptTypeId::from_raw_unchecked(1)),
        1
    );
    assert_eq!(script_types.user_field_size(ScriptTypeId::from_raw_unchecked(1)), 0);
    assert_eq!(script_types.field_blob_size(ScriptTypeId::from_raw_unchecked(2)), 8);
    assert_eq!(
        script_types.field_blob_alignment(ScriptTypeId::from_raw_unchecked(2)),
        8
    );
    assert_eq!(script_types.user_field_size(ScriptTypeId::from_raw_unchecked(2)), 8);
}
