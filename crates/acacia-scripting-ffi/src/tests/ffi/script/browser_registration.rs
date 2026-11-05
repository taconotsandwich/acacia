use super::support::*;

#[test]
fn registration_commit_uses_preinstalled_paired_metadata() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let name = "Game.BrowserScript";
    let entry = fixed_i32_field_map_entry(name, "Value");
    world.insert_resource(preloaded_named_field_map(
        std::slice::from_ref(&entry),
        &[name],
    ));

    assert_eq!(acacia_script_registration_begin(), StatusCode::Ok);
    assert_eq!(
        register_type_with_metadata(
            FfiScriptTypeId(entry.type_id),
            name,
            entry.layout_fingerprint,
        ),
        StatusCode::Ok
    );
    assert_eq!(
        acacia_script_registration_commit(),
        StatusCode::Ok,
        "{}",
        acacia_scripting_core::error_buffer::peek_last_error()
    );

    let script_types = world.resource::<ScriptTypeMap>();
    let type_id = ScriptTypeId(entry.type_id);
    assert!(!script_types.registration_set_active());
    assert!(script_types.get(type_id).is_some());
    assert_eq!(script_types.user_field_size(type_id), 4);
    assert!(
        world
            .resource::<FieldMapResource>()
            .get_by_id(entry.type_id)
            .is_some()
    );

    clear_world_ptr();
}

#[test]
fn registration_commit_without_installed_metadata_aborts_staged_set() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    assert_eq!(acacia_script_registration_begin(), StatusCode::Ok);
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    assert_eq!(
        acacia_script_registration_commit(),
        StatusCode::InternalError
    );
    let script_types = world.resource::<ScriptTypeMap>();
    assert!(!script_types.registration_set_active());
    assert!(script_types.get(ScriptTypeId::from(TYPE_ID)).is_none());

    clear_world_ptr();
}
