use super::*;

mod lifecycle;

#[test]
fn attach_pending_managed_scripts_retains_failed_pending_fields_for_retry() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    static ENTER_CALLS: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "C" fn fake_enter(
        _buf_ptr: *const u8,
        _buf_len: i32,
        _out_buf_ptr: *mut *mut u8,
        _out_buf_len: *mut i32,
    ) -> i32 {
        ENTER_CALLS.fetch_add(1, Ordering::SeqCst);
        0
    }
    unsafe extern "C" fn fake_free(_ptr: *mut u8) {}

    let mut world = acacia_ecs::World::new();
    world.insert_resource(acacia_script_cs::dispatch::ManagedPlayDispatcher {
        enter: fake_enter,
        begin_generation: noop_managed_play_transition,
        begin_exit: noop_managed_play_transition,
        exit: noop_managed_play_transition,
        free: fake_free,
        apply_project_renderer: None,
    });
    install_test_script_dispatch_scope(&mut world);

    let entity = world.spawn();
    world.register_component::<acacia_scripting_core::PendingScriptFields>("PendingScriptFields");
    let mut pending = acacia_scripting_core::PendingScriptFields::default();
    pending
        .scripts
        .insert("Game.Scripts.Spawned".to_string(), Vec::new());
    world.add_component(entity, pending);

    attach_pending_managed_scripts(&mut world);
    assert_eq!(ENTER_CALLS.load(Ordering::SeqCst), 1);
    assert!(
        world
            .get_component::<acacia_scripting_core::PendingScriptFields>(entity)
            .is_some(),
        "failed pending script fields must remain retryable"
    );

    attach_pending_managed_scripts(&mut world);
    assert_eq!(ENTER_CALLS.load(Ordering::SeqCst), 2);
}

#[test]
fn pending_managed_script_attach_pass_installs_once_and_recurs() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    static ENTER_CALLS: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "C" fn fake_enter(
        _buf_ptr: *const u8,
        _buf_len: i32,
        _out_buf_ptr: *mut *mut u8,
        _out_buf_len: *mut i32,
    ) -> i32 {
        ENTER_CALLS.fetch_add(1, Ordering::SeqCst);
        0
    }
    unsafe extern "C" fn fake_free(_ptr: *mut u8) {}

    ENTER_CALLS.store(0, Ordering::SeqCst);
    let mut app = App::new();
    app.world
        .insert_resource(acacia_script_cs::dispatch::ManagedPlayDispatcher {
            enter: fake_enter,
            begin_generation: noop_managed_play_transition,
            begin_exit: noop_managed_play_transition,
            exit: noop_managed_play_transition,
            free: fake_free,
            apply_project_renderer: None,
        });
    install_test_script_dispatch_scope(&mut app.world);

    let entity = app.world.spawn();
    app.world
        .register_component::<acacia_scripting_core::PendingScriptFields>("PendingScriptFields");
    let mut pending = acacia_scripting_core::PendingScriptFields::default();
    pending
        .scripts
        .insert("Game.Scripts.Spawned".to_string(), Vec::new());
    app.world.add_component(entity, pending);

    install_pending_managed_script_attach_pass(&mut app);
    install_pending_managed_script_attach_pass(&mut app);

    app.run_once();
    assert_eq!(ENTER_CALLS.load(Ordering::SeqCst), 1);

    app.update();
    assert_eq!(ENTER_CALLS.load(Ordering::SeqCst), 2);
}

#[test]
fn attach_pending_managed_scripts_uses_canonical_name_for_historical_type() {
    use std::sync::Mutex;

    const CURRENT_NAME: &str = "Game.Current";
    const LEGACY_NAME: &str = "Game.Legacy";
    static REQUEST_NAMES: Mutex<Vec<String>> = Mutex::new(Vec::new());

    unsafe extern "C" fn fake_enter(
        buf_ptr: *const u8,
        buf_len: i32,
        out_buf_ptr: *mut *mut u8,
        out_buf_len: *mut i32,
    ) -> i32 {
        let request = unsafe { std::slice::from_raw_parts(buf_ptr, buf_len as usize) };
        let entity_bits = u64::from_le_bytes(request[0..8].try_into().unwrap());
        let name_len = u16::from_le_bytes(request[8..10].try_into().unwrap()) as usize;
        REQUEST_NAMES.lock().unwrap().push(
            std::str::from_utf8(&request[10..10 + name_len])
                .unwrap()
                .to_owned(),
        );

        let mut response = vec![0u8; 32];
        response[0..8].copy_from_slice(&entity_bits.to_le_bytes());
        response[8..16].copy_from_slice(&script_type_id_from_name(CURRENT_NAME).to_le_bytes());
        response[16..24].copy_from_slice(&1234u64.to_le_bytes());
        let ptr = response.as_mut_ptr();
        std::mem::forget(response);
        unsafe {
            *out_buf_ptr = ptr;
            *out_buf_len = 32;
        }
        1
    }
    unsafe extern "C" fn fake_free(ptr: *mut u8) {
        if !ptr.is_null() {
            unsafe {
                drop(Vec::from_raw_parts(ptr, 32, 32));
            }
        }
    }

    REQUEST_NAMES.lock().unwrap().clear();
    let mut world = acacia_ecs::World::new();
    world.insert_resource(acacia_script_cs::dispatch::ManagedPlayDispatcher {
        enter: fake_enter,
        begin_generation: noop_managed_play_transition,
        begin_exit: noop_managed_play_transition,
        exit: noop_managed_play_transition,
        free: fake_free,
        apply_project_renderer: None,
    });
    install_test_script_dispatch_scope(&mut world);
    install_test_managed_lifecycle_dispatcher(&mut world);
    world.insert_resource(acacia_scripting_core::ManagedScriptStore::new());

    let type_id = acacia_scripting_core::ScriptTypeId(script_type_id_from_name(CURRENT_NAME));
    let mut script_types = acacia_scripting_core::ScriptTypeMap::new();
    script_types.register(
        type_id,
        CURRENT_NAME.to_owned(),
        TEST_LAYOUT_FINGERPRINT,
        acacia_scripting_core::CallbackMask::NONE,
    );
    world.insert_resource(script_types);

    let mut field_map = acacia_script_cs::field_map::FieldMapResource::from_entries(vec![
        acacia_scripting_core::field_map::seal_script_layout_fingerprint(
            acacia_scripting_core::field_map::FieldBlobEntry {
                network_schema_id: 0,
                type_id: type_id.0,
                layout_fingerprint: 0,
                type_aliases: vec![script_type_id_from_name(LEGACY_NAME)],
                blob_size: 0,
                blob_alignment: 1,
                fields: vec![],
                dynamic_fields: vec![],
                default_blob: vec![],
                dynamic_defaults: vec![],
            },
        )
        .expect("seal canonical v8 field-map fixture"),
    ]);
    field_map.register_name(CURRENT_NAME.to_owned(), type_id.0);
    world.insert_resource(field_map);

    let entity = world.spawn();
    acacia_scripting_core::PendingScriptFields::register(&mut world);
    let mut pending = acacia_scripting_core::PendingScriptFields::default();
    pending.insert_authored(LEGACY_NAME.to_owned(), b"Value = 7\n".to_vec());
    world.add_component(entity, pending);

    let report = attach_pending_managed_scripts_report(&mut world);

    assert_eq!(REQUEST_NAMES.lock().unwrap().as_slice(), [CURRENT_NAME]);
    assert_eq!(report.attempted_names, vec![CURRENT_NAME]);
    assert_eq!(report.attached, 1);
    assert_eq!(report.failed, 0);
    assert!(world
        .resource::<acacia_scripting_core::ManagedScriptStore>()
        .contains(entity, type_id));
    assert!(world
        .get_component::<acacia_scripting_core::PendingScriptFields>(entity)
        .is_none());
}

#[test]
fn attach_pending_managed_scripts_rejects_historical_name_collision() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    const CURRENT_NAME: &str = "Game.Current";
    const LEGACY_NAME: &str = "Game.Legacy";
    static ENTER_CALLS: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "C" fn fake_enter(
        _buf_ptr: *const u8,
        _buf_len: i32,
        _out_buf_ptr: *mut *mut u8,
        _out_buf_len: *mut i32,
    ) -> i32 {
        ENTER_CALLS.fetch_add(1, Ordering::SeqCst);
        0
    }
    unsafe extern "C" fn fake_free(_ptr: *mut u8) {}

    ENTER_CALLS.store(0, Ordering::SeqCst);
    let mut world = acacia_ecs::World::new();
    world.insert_resource(acacia_script_cs::dispatch::ManagedPlayDispatcher {
        enter: fake_enter,
        begin_generation: noop_managed_play_transition,
        begin_exit: noop_managed_play_transition,
        exit: noop_managed_play_transition,
        free: fake_free,
        apply_project_renderer: None,
    });
    install_test_script_dispatch_scope(&mut world);
    let current_id = script_type_id_from_name(CURRENT_NAME);
    let mut field_map = acacia_script_cs::field_map::FieldMapResource::from_entries(vec![
        acacia_scripting_core::field_map::seal_script_layout_fingerprint(
            acacia_scripting_core::field_map::FieldBlobEntry {
                network_schema_id: 0,
                type_id: current_id,
                layout_fingerprint: 0,
                type_aliases: vec![script_type_id_from_name(LEGACY_NAME)],
                blob_size: 0,
                blob_alignment: 1,
                fields: vec![],
                dynamic_fields: vec![],
                default_blob: vec![],
                dynamic_defaults: vec![],
            },
        )
        .expect("seal canonical v8 field-map fixture"),
    ]);
    field_map.register_name(CURRENT_NAME.to_owned(), current_id);
    world.insert_resource(field_map);

    let entity = world.spawn();
    acacia_scripting_core::PendingScriptFields::register(&mut world);
    let mut pending = acacia_scripting_core::PendingScriptFields::default();
    pending.insert_authored(CURRENT_NAME.to_owned(), Vec::new());
    pending.insert_authored(LEGACY_NAME.to_owned(), Vec::new());
    world.add_component(entity, pending);

    let report = attach_pending_managed_scripts_report(&mut world);

    assert_eq!(ENTER_CALLS.load(Ordering::SeqCst), 0);
    assert_eq!(report.attempted, 2);
    assert_eq!(report.attached, 0);
    assert_eq!(report.failed, 2);
    assert_eq!(report.failed_details.len(), 2);
    assert!(report
        .failed_details
        .iter()
        .all(|detail| detail.contains(CURRENT_NAME) && detail.contains(LEGACY_NAME)));
    let retained = world
        .get_component::<acacia_scripting_core::PendingScriptFields>(entity)
        .expect("colliding pending scripts must remain retryable");
    assert_eq!(retained.scripts.len(), 2);
    assert!(retained.scripts.contains_key(CURRENT_NAME));
    assert!(retained.scripts.contains_key(LEGACY_NAME));
}
