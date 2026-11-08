use super::support::*;

thread_local! {
    static TERMINAL_REENTRY_STATUSES: RefCell<Vec<StatusCode>> = const { RefCell::new(Vec::new()) };
}

fn reset_terminal_reentry() {
    TERMINAL_REENTRY_STATUSES.with(|statuses| statuses.borrow_mut().clear());
}

fn mock_disable_reenters_terminal_apis(gc: u64, entity_bits: u64) {
    mock_disable(gc, entity_bits);
    CALLBACK_ORDER.with(|order| order.borrow_mut().push("disable"));
    let entity = FfiEntity(entity_bits);
    let attachment_identity = acacia_scripting_core::ffi::access::read_world(|world| {
        script_attachment_identity(world, entity, TYPE_ID)
    })
    .expect("disable callback must retain world access");
    let results = [
        acacia_script_detach(entity, TYPE_ID),
        acacia_script_detach(entity, TYPE_ID),
        acacia_script_set_enabled(entity, TYPE_ID, attachment_identity, FfiBool::TRUE),
    ];
    TERMINAL_REENTRY_STATUSES.with(|statuses| statuses.borrow_mut().extend(results));
}

fn mock_destroy_reenters_terminal_apis(gc: u64, entity_bits: u64) {
    mock_destroy(gc, entity_bits);
    CALLBACK_ORDER.with(|order| order.borrow_mut().push("destroy"));
    let entity = FfiEntity(entity_bits);
    let attachment_identity = acacia_scripting_core::ffi::access::read_world(|world| {
        script_attachment_identity(world, entity, TYPE_ID)
    })
    .expect("destroy callback must retain world access");
    let results = [
        acacia_script_detach(entity, TYPE_ID),
        acacia_script_set_enabled(entity, TYPE_ID, attachment_identity, FfiBool::TRUE),
    ];
    TERMINAL_REENTRY_STATUSES.with(|statuses| statuses.borrow_mut().extend(results));
}

#[test]
fn disable_self_detach_drains_one_destroy_and_rejects_duplicate_terminal_mutation() {
    reset_lifecycle_counts();
    reset_terminal_reentry();
    let mut world = setup_world_with_lifecycle();
    enter_world(&mut world, |scope| {
        register_type(TYPE_ID);
        let entity = acacia_entity_create();
        assert_eq!(
            acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
            StatusCode::Ok
        );
        reset_lifecycle_counts();
        reset_terminal_reentry();
        DISABLE_HOOK.with(|hook| hook.set(Some(mock_disable_reenters_terminal_apis)));
        DESTROY_HOOK.with(|hook| hook.set(Some(mock_destroy_reenters_terminal_apis)));

        let identity = scope.with_mut(|world| script_attachment_identity(world, entity, TYPE_ID));
        assert_eq!(
            acacia_script_set_enabled(entity, TYPE_ID, identity, FfiBool::FALSE),
            StatusCode::Ok
        );

        assert_eq!(DISABLE_COUNT.with(Cell::get), 1);
        assert_eq!(DESTROY_COUNT.with(Cell::get), 1);
        assert_eq!(
            CALLBACK_ORDER.with(|order| order.borrow().clone()),
            vec!["bind", "disable", "destroy"]
        );
        assert_eq!(
            TERMINAL_REENTRY_STATUSES.with(|statuses| statuses.borrow().clone()),
            vec![
                StatusCode::Ok,
                StatusCode::ScriptNotFound,
                StatusCode::ScriptNotFound,
                StatusCode::ScriptNotFound,
                StatusCode::ScriptNotFound,
            ]
        );
        scope.with_mut(|world| assert!(world.is_alive(acacia_core::Entity::from(entity))));
        assert_eq!(collect_handles(entity), (StatusCode::Ok, Vec::new()));
    })
    .expect("no world is bound");
}

#[test]
fn detach_terminal_callbacks_reject_reentry_and_release_handle_once() {
    reset_lifecycle_counts();
    reset_terminal_reentry();
    let mut world = setup_world_with_lifecycle();
    enter_world(&mut world, |scope| {
        register_type(TYPE_ID);
        let entity = acacia_entity_create();
        assert_eq!(
            acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
            StatusCode::Ok
        );
        reset_lifecycle_counts();
        reset_terminal_reentry();
        DISABLE_HOOK.with(|hook| hook.set(Some(mock_disable_reenters_terminal_apis)));
        DESTROY_HOOK.with(|hook| hook.set(Some(mock_destroy_reenters_terminal_apis)));

        assert_eq!(acacia_script_detach(entity, TYPE_ID), StatusCode::Ok);

        assert_eq!(DISABLE_COUNT.with(Cell::get), 1);
        assert_eq!(DESTROY_COUNT.with(Cell::get), 1);
        assert_eq!(
            CALLBACK_ORDER.with(|order| order.borrow().clone()),
            vec!["disable", "destroy"]
        );
        assert_eq!(
            TERMINAL_REENTRY_STATUSES.with(|statuses| statuses.borrow().clone()),
            vec![StatusCode::ScriptNotFound; 5]
        );
        scope.with_mut(|world| assert!(world.is_alive(acacia_core::Entity::from(entity))));
        assert_eq!(collect_handles(entity), (StatusCode::Ok, Vec::new()));
    })
    .expect("no world is bound");
}
