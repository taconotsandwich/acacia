use super::support::*;

#[test]
fn register_type_no_world_returns_internal_error() {
    clear_world_ptr();
    let status = register_type(TYPE_ID);
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn attach_without_registered_type_returns_script_not_found() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let entity = acacia_entity_create();
    let status = acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
    assert_eq!(status, StatusCode::ScriptNotFound);

    clear_world_ptr();
}

#[test]
fn attach_success() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    register_type(TYPE_ID);
    let entity = acacia_entity_create();
    let status = acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
    assert_eq!(status, StatusCode::Ok);

    clear_world_ptr();
}

#[test]
fn attach_rejects_zero_gc_handle() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    register_type(TYPE_ID);
    let entity = acacia_entity_create();
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, FfiGCHandle(0)),
        StatusCode::InvalidArgument
    );
    assert!(!world.resource::<ManagedScriptStore>().contains(
        acacia_core::Entity::from(entity),
        ScriptTypeId::from(TYPE_ID)
    ));

    clear_world_ptr();
}

#[test]
fn attach_to_dead_entity_returns_entity_dead() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    register_type(TYPE_ID);
    let entity = acacia_entity_create();
    acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);
    let status = acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
    assert_eq!(status, StatusCode::EntityDead);

    clear_world_ptr();
}

#[test]
fn detach_success() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    register_type(TYPE_ID);
    let entity = acacia_entity_create();
    acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
    let status = acacia_script_detach(entity, TYPE_ID);
    assert_eq!(status, StatusCode::Ok);

    clear_world_ptr();
}

#[test]
fn detach_not_found_returns_script_not_found() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let entity = acacia_entity_create();
    let status = acacia_script_detach(entity, TYPE_ID);
    assert_eq!(status, StatusCode::ScriptNotFound);

    clear_world_ptr();
}

#[test]
fn set_enabled_false_disables_script() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    register_type(TYPE_ID);
    let entity = acacia_entity_create();
    acacia_script_attach(entity, TYPE_ID, GC_HANDLE);

    let identity = script_attachment_identity(&world, entity, TYPE_ID);
    let status = acacia_script_set_enabled(entity, TYPE_ID, identity, FfiBool::FALSE);
    assert_eq!(status, StatusCode::Ok);

    clear_world_ptr();

    let e = acacia_core::Entity::from(entity);
    assert!(!acacia_scripting_core::managed_component::is_enabled(
        &world,
        e,
        ScriptTypeId::from(TYPE_ID)
    ));
}

#[test]
fn set_enabled_no_script_returns_not_found() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let entity = acacia_entity_create();
    let status = acacia_script_set_enabled(entity, TYPE_ID, 1, FfiBool::FALSE);
    assert_eq!(status, StatusCode::ScriptNotFound);

    clear_world_ptr();
}

#[test]
fn set_enabled_dead_entity_returns_entity_dead() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let entity = acacia_entity_create();
    acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);
    let status = acacia_script_set_enabled(entity, TYPE_ID, 1, FfiBool::FALSE);
    assert_eq!(status, StatusCode::EntityDead);

    clear_world_ptr();
}

#[test]
fn stale_attachment_identity_cannot_toggle_same_key_replacement() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    let entity = acacia_entity_create();
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );
    let stale_identity = script_attachment_identity(&world, entity, TYPE_ID);
    assert_eq!(acacia_script_detach(entity, TYPE_ID), StatusCode::Ok);
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, FfiGCHandle(0xbeef)),
        StatusCode::Ok
    );
    let replacement_identity = script_attachment_identity(&world, entity, TYPE_ID);
    assert_ne!(replacement_identity, stale_identity);

    assert_eq!(
        acacia_script_set_enabled(entity, TYPE_ID, stale_identity, FfiBool::FALSE),
        StatusCode::InvalidHandle
    );
    assert!(acacia_scripting_core::managed_component::is_enabled(
        &world,
        acacia_core::Entity::from(entity),
        ScriptTypeId::from(TYPE_ID)
    ));
    assert_eq!(
        acacia_script_set_enabled(entity, TYPE_ID, replacement_identity, FfiBool::FALSE),
        StatusCode::Ok
    );
    assert!(!acacia_scripting_core::managed_component::is_enabled(
        &world,
        acacia_core::Entity::from(entity),
        ScriptTypeId::from(TYPE_ID)
    ));

    clear_world_ptr();
}

#[test]
fn attach_no_world_returns_internal_error() {
    clear_world_ptr();
    let status = acacia_script_attach(FfiEntity(1), TYPE_ID, GC_HANDLE);
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn detach_no_world_returns_internal_error() {
    clear_world_ptr();
    let status = acacia_script_detach(FfiEntity(1), TYPE_ID);
    assert_eq!(status, StatusCode::InternalError);
}
