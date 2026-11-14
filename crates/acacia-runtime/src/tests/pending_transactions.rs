use super::*;

static PENDING_TRANSACTION_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn attach_pending_managed_scripts_rejects_missing_dispatch_scope_before_managed_enter() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    const SCRIPT_NAME: &str = "Game.Scripts.Unscoped";
    static ENTER_CALLS: AtomicUsize = AtomicUsize::new(0);

    extern "C" fn fake_enter(
        _buf_ptr: *const u8,
        _buf_len: i32,
        _out_buf_ptr: *mut *mut u8,
        _out_buf_len: *mut i32,
    ) -> i32 {
        ENTER_CALLS.fetch_add(1, Ordering::SeqCst);
        0
    }

    extern "C" fn fake_free(_ptr: *mut u8) {}

    ENTER_CALLS.store(0, Ordering::SeqCst);
    let mut world = acacia_ecs::World::new();
    world.insert_resource(acacia_script_cs::dispatch::ManagedPlayDispatcher {
        enter: fake_enter,
        begin_generation: noop_managed_play_transition,
        begin_exit: noop_managed_play_transition,
        exit: noop_managed_play_transition,
        free: fake_free,
    });
    world.insert_resource(acacia_scripting_core::ManagedScriptStore::new());

    let type_id = acacia_scripting_core::ScriptTypeId(script_type_id_from_name(SCRIPT_NAME));
    let mut script_types = acacia_scripting_core::ScriptTypeMap::new();
    script_types.register(
        type_id,
        SCRIPT_NAME.to_owned(),
        TEST_LAYOUT_FINGERPRINT,
        acacia_scripting_core::CallbackMask::NONE,
    );
    world.insert_resource(script_types);

    let entity = world.spawn();
    acacia_scripting_core::PendingScriptFields::register(&mut world);
    let mut pending = acacia_scripting_core::PendingScriptFields::default();
    pending.insert_authored_fields(
        SCRIPT_NAME.to_owned(),
        acacia_binary::binary_value::encode_table(&acacia_binary::Table::new()).unwrap(),
    );
    world.add_component(entity, pending);

    let report = attach_pending_managed_scripts_report(&mut world);

    assert_eq!(ENTER_CALLS.load(Ordering::SeqCst), 0);
    assert_eq!(report.attempted, 1);
    assert_eq!(report.attached, 0);
    assert_eq!(report.failed, 1);
    assert_eq!(report.failed_details.len(), 1);
    assert!(
        !world
            .resource::<acacia_scripting_core::ManagedScriptStore>()
            .contains(entity, type_id)
    );
    assert!(
        world
            .get_component::<acacia_scripting_core::PendingScriptFields>(entity)
            .is_some()
    );
}

#[test]
fn registered_script_scope_poison_rejects_the_next_callback_before_invocation() {
    let _serial = PENDING_TRANSACTION_TEST_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    acacia_scripting_core::script_fatal::clear();
    let mut world = acacia_ecs::World::new();
    install_test_script_dispatch_scope(&mut world);

    let mut fatal_callback_count = 0usize;
    let fatal_scope = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        crate::managed_scripts::run_registered_script_dispatch_scope(&mut world, |_| {
            fatal_callback_count += 1;
            acacia_scripting_core::script_fatal::report(
                acacia_scripting_core::script_fatal::EngineAccessFatal {
                    violation:
                        acacia_scripting_core::script_fatal::EngineAccessViolation::NoActiveWorld,
                    entity_bits: 0x1_0000_0007,
                    script_type_id: 0xA11C_E001,
                    message: "registered scope reported a fatal".to_owned(),
                },
            );
        })
    }));

    assert!(fatal_scope.is_err());
    assert_eq!(fatal_callback_count, 1);
    assert!(acacia_scripting_core::managed_dispatch::is_managed_dispatch_poisoned(&world));
    assert!(!acacia_scripting_core::script_fatal::is_pending());

    let mut rejected_callback_count = 0usize;
    let rejected_scope = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        crate::managed_scripts::run_registered_script_dispatch_scope(&mut world, |_| {
            rejected_callback_count += 1;
        })
    }));

    assert!(rejected_scope.is_err());
    assert_eq!(rejected_callback_count, 0);
    assert!(acacia_scripting_core::managed_dispatch::is_managed_dispatch_poisoned(&world));
    assert!(!acacia_scripting_core::script_fatal::is_pending());

    acacia_scripting_core::managed_dispatch::reset_managed_dispatch_after_play_exit(&mut world);
    assert!(!acacia_scripting_core::managed_dispatch::is_managed_dispatch_poisoned(&world));
}

#[test]
fn attach_pending_managed_scripts_poison_on_malformed_managed_response() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    static FREE_CALLS: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "C" fn fake_enter(
        _buf_ptr: *const u8,
        _buf_len: i32,
        out_buf_ptr: *mut *mut u8,
        out_buf_len: *mut i32,
    ) -> i32 {
        let response = Box::new([0u8; 31]);
        // SAFETY: The host passes `&mut out_ptr` and `&mut out_len`, live locals aligned for `*mut
        // u8` and `i32`. The pointer written owns a leaked `Box<[u8; 31]>`, and 31 is its real
        // length; the host rejects the non-canonical length without reading past it.
        unsafe {
            out_buf_ptr.write(Box::into_raw(response).cast::<u8>());
            out_buf_len.write(31);
        }
        1
    }

    unsafe extern "C" fn fake_free(ptr: *mut u8) {
        FREE_CALLS.fetch_add(1, Ordering::SeqCst);
        if !ptr.is_null() {
            // SAFETY: A non-null `ptr` here is the `Box<[u8; 31]>` that `fake_enter` leaked, passed
            // back by the host exactly once, so rebuilding that box type frees it with its original
            // layout.
            unsafe {
                drop(Box::from_raw(ptr.cast::<[u8; 31]>()));
            }
        }
    }

    let _serial = PENDING_TRANSACTION_TEST_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    FREE_CALLS.store(0, Ordering::SeqCst);
    acacia_scripting_core::script_fatal::clear();

    let mut world = acacia_ecs::World::new();
    world.insert_resource(acacia_script_cs::dispatch::ManagedPlayDispatcher {
        enter: fake_enter,
        begin_generation: noop_managed_play_transition,
        begin_exit: noop_managed_play_transition,
        exit: noop_managed_play_transition,
        free: fake_free,
    });
    install_test_script_dispatch_scope(&mut world);

    let entity = world.spawn();
    world.register_component::<acacia_scripting_core::PendingScriptFields>("PendingScriptFields");
    let mut pending = acacia_scripting_core::PendingScriptFields::default();
    pending.insert_authored_fields(
        "Game.Scripts.Malformed".to_owned(),
        empty_test_authored_fields(),
    );
    world.add_component(entity, pending);

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = attach_pending_managed_scripts_report(&mut world);
    }));

    assert!(result.is_err());
    assert_eq!(FREE_CALLS.load(Ordering::SeqCst), 1);
    assert!(acacia_scripting_core::managed_dispatch::is_managed_dispatch_poisoned(&world));
    assert!(
        world
            .get_component::<acacia_scripting_core::PendingScriptFields>(entity)
            .is_some()
    );

    acacia_scripting_core::managed_dispatch::reset_managed_dispatch_after_play_exit(&mut world);
}

#[test]
fn attach_pending_managed_scripts_poison_on_zero_managed_handle() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    static FREE_CALLS: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "C" fn fake_enter(
        buf_ptr: *const u8,
        _buf_len: i32,
        out_buf_ptr: *mut *mut u8,
        out_buf_len: *mut i32,
    ) -> i32 {
        // SAFETY: The host's request starts with the 8 little-endian entity bytes of its single
        // entry, which holds at least 14 bytes, so 8 bytes are readable at `buf_ptr`;
        // `read_unaligned` needs no alignment from the `Vec<u8>` buffer.
        let entity_bits = unsafe { buf_ptr.cast::<u64>().read_unaligned() };
        let mut response = Box::new([0u8; 32]);
        response[0..8].copy_from_slice(&entity_bits.to_le_bytes());
        // SAFETY: Both out-pointers are the host's live `&mut out_ptr` and `&mut out_len` locals,
        // aligned for `*mut u8` and `i32`; the pointer written owns a leaked `Box<[u8; 32]>` whose
        // length is the 32 written.
        unsafe {
            out_buf_ptr.write(Box::into_raw(response).cast::<u8>());
            out_buf_len.write(32);
        }
        1
    }

    unsafe extern "C" fn fake_free(ptr: *mut u8) {
        FREE_CALLS.fetch_add(1, Ordering::SeqCst);
        if !ptr.is_null() {
            // SAFETY: The host returns the pointer `fake_enter` wrote exactly once, and it came
            // from `Box::into_raw` of a `Box<[u8; 32]>`, so rebuilding that box type releases it
            // with the same layout.
            unsafe {
                drop(Box::from_raw(ptr.cast::<[u8; 32]>()));
            }
        }
    }

    let _serial = PENDING_TRANSACTION_TEST_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    FREE_CALLS.store(0, Ordering::SeqCst);
    acacia_scripting_core::script_fatal::clear();

    let mut world = acacia_ecs::World::new();
    world.insert_resource(acacia_script_cs::dispatch::ManagedPlayDispatcher {
        enter: fake_enter,
        begin_generation: noop_managed_play_transition,
        begin_exit: noop_managed_play_transition,
        exit: noop_managed_play_transition,
        free: fake_free,
    });
    install_test_script_dispatch_scope(&mut world);

    let entity = world.spawn();
    world.register_component::<acacia_scripting_core::PendingScriptFields>("PendingScriptFields");
    let mut pending = acacia_scripting_core::PendingScriptFields::default();
    pending.insert_authored_fields(
        "Game.Scripts.ZeroHandle".to_owned(),
        empty_test_authored_fields(),
    );
    world.add_component(entity, pending);

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = attach_pending_managed_scripts_report(&mut world);
    }));

    assert!(result.is_err());
    assert_eq!(FREE_CALLS.load(Ordering::SeqCst), 1);
    assert!(acacia_scripting_core::managed_dispatch::is_managed_dispatch_poisoned(&world));
    assert!(
        world
            .get_component::<acacia_scripting_core::PendingScriptFields>(entity)
            .is_some()
    );

    acacia_scripting_core::managed_dispatch::reset_managed_dispatch_after_play_exit(&mut world);
}
