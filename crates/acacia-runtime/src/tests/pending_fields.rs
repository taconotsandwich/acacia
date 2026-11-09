use super::*;

#[test]
fn clone_during_pending_window_round_trips_fields_to_attach_pass() {
    use std::sync::Mutex;

    // Records (entity_bits, binary fields) requested from managed instantiation.
    static ENTER_REQUESTS: Mutex<Vec<(u64, Vec<u8>)>> = Mutex::new(Vec::new());

    unsafe extern "C" fn recording_enter(
        buf_ptr: *const u8,
        buf_len: i32,
        _out_buf_ptr: *mut *mut u8,
        _out_buf_len: *mut i32,
    ) -> i32 {
        // Decode the request buffer: repeated
        // entity_bits(8) | name_len(2) | name | fields_len(4) | fields.
        // SAFETY: The host attach path hands `play.enter` the pointer and length of its live
        // encoded request `Vec<u8>`, so `buf_len` initialized bytes are readable at `buf_ptr` for
        // this call; the slice is only read and never outlives it.
        let buf = unsafe { std::slice::from_raw_parts(buf_ptr, buf_len as usize) };
        let mut off = 0usize;
        let mut out = ENTER_REQUESTS.lock().unwrap();
        while off + 10 <= buf.len() {
            let entity_bits = u64::from_le_bytes(buf[off..off + 8].try_into().unwrap());
            off += 8;
            let name_len = u16::from_le_bytes(buf[off..off + 2].try_into().unwrap()) as usize;
            off += 2 + name_len;
            let fields_len = u32::from_le_bytes(buf[off..off + 4].try_into().unwrap()) as usize;
            off += 4;
            let fields = buf[off..off + fields_len].to_vec();
            off += fields_len;
            out.push((entity_bits, fields));
        }
        // Return no shells: this test asserts on the instantiation request, not
        // on managed shell creation (which requires the real managed runtime).
        0
    }
    unsafe extern "C" fn noop_free(_ptr: *mut u8) {}

    ENTER_REQUESTS.lock().unwrap().clear();

    let mut world = acacia_ecs::World::new();
    world.insert_resource(acacia_script_cs::dispatch::ManagedPlayDispatcher {
        enter: recording_enter,
        begin_generation: noop_managed_play_transition,
        begin_exit: noop_managed_play_transition,
        exit: noop_managed_play_transition,
        free: noop_free,
    });
    world.insert_resource(acacia_scripting_core::ScriptTypeMap::new());
    install_test_script_dispatch_scope(&mut world);

    // Register WITH clone glue, then stage authored fields on the source.
    acacia_scripting_core::PendingScriptFields::register(&mut world);
    let source = world.spawn();
    let mut pending = acacia_scripting_core::PendingScriptFields::default();
    let field_payload = test_authored_fields(&[(
        "speed",
        acacia_scripting_core::field_tlv::AuthoredValue::Float(7.5),
    )]);
    pending.insert_authored_fields("Game.Scripts.Spawned".to_string(), field_payload.clone());
    world.add_component(source, pending);

    // Clone during the pending window -- before the attach pass runs.
    let clone = world
        .clone_entity_recursive(source, None)
        .expect("clone succeeds");

    attach_pending_managed_scripts(&mut world);

    let requests = ENTER_REQUESTS.lock().unwrap().clone();
    let entity_bits = |e: acacia_core::Entity| (e.generation() as u64) << 32 | e.index() as u64;
    let src_bits = entity_bits(source);
    let clone_bits = entity_bits(clone);
    let src_reqs: Vec<_> = requests.iter().filter(|(b, _)| *b == src_bits).collect();
    let clone_reqs: Vec<_> = requests.iter().filter(|(b, _)| *b == clone_bits).collect();
    assert_eq!(src_reqs.len(), 1, "source instantiated exactly once");
    assert_eq!(clone_reqs.len(), 1, "clone instantiated exactly once");
    assert_eq!(
        src_reqs[0].1, clone_reqs[0].1,
        "clone's deep-copied fields round-trip to the attach pass identical to the source"
    );
    assert_eq!(src_reqs[0].1, field_payload);

    let source_pending = world
        .get_component::<acacia_scripting_core::PendingScriptFields>(source)
        .expect("failed source attach remains pending");
    let clone_pending = world
        .get_component::<acacia_scripting_core::PendingScriptFields>(clone)
        .expect("failed clone attach remains pending");
    assert_eq!(source_pending.scripts, clone_pending.scripts);
    assert!(!std::ptr::eq(&*source_pending, &*clone_pending));
}

#[test]
fn attach_pending_managed_scripts_hydrates_authored_field_blob_in_managed_storage() {
    use std::sync::atomic::{AtomicU64, Ordering};

    const SCRIPT_NAME: &str = "Game.Scripts.Spawned";
    const ASSET_ID: &str = "00000000-0000-0000-0000-000000000001";
    static FREED_RESPONSE_HANDLE: AtomicU64 = AtomicU64::new(u64::MAX);

    unsafe extern "C" fn fake_enter(
        buf_ptr: *const u8,
        _buf_len: i32,
        out_buf_ptr: *mut *mut u8,
        out_buf_len: *mut i32,
    ) -> i32 {
        // SAFETY: The host passes its encoded attach request, which starts with the 8 entity bits
        // of the first instance. The request is a byte buffer with no alignment promise, so the
        // bits are read unaligned.
        let entity_bits = unsafe { buf_ptr.cast::<u64>().read_unaligned() };
        let type_id = script_type_id_from_name(SCRIPT_NAME);
        let mut response = vec![0u8; 32];
        response[0..8].copy_from_slice(&entity_bits.to_le_bytes());
        response[8..16].copy_from_slice(&type_id.to_le_bytes());
        response[16..24].copy_from_slice(&1234u64.to_le_bytes());
        let ptr = response.as_mut_ptr();
        std::mem::forget(response);
        // SAFETY: The out-pointers are the host's `&mut out_ptr` and `&mut out_len` locals, live
        // and aligned for `*mut u8` and `i32`. The written pointer owns the leaked 32-byte
        // `vec![0u8; 32]` buffer, so length 32 matches it.
        unsafe {
            *out_buf_ptr = ptr;
            *out_buf_len = 32;
        }
        1
    }
    unsafe extern "C" fn fake_free(ptr: *mut u8) {
        if !ptr.is_null() {
            // SAFETY: `ptr` is the one `fake_enter` returned: a leaked `vec![0u8; 32]`, whose
            // capacity std guarantees is exactly 32, filled with 32 initialized bytes. The host
            // frees it once, so reading 32 bytes and rebuilding the `Vec` with length and capacity
            // 32 is the exact inverse of the leak.
            unsafe {
                let bytes = std::slice::from_raw_parts(ptr, 32);
                FREED_RESPONSE_HANDLE.store(
                    u64::from_le_bytes(bytes[16..24].try_into().unwrap()),
                    Ordering::SeqCst,
                );
                drop(Vec::from_raw_parts(ptr, 32, 32));
            }
        }
    }
    FREED_RESPONSE_HANDLE.store(u64::MAX, Ordering::SeqCst);
    let mut world = acacia_ecs::World::new();
    world.insert_resource(acacia_script_cs::dispatch::ManagedPlayDispatcher {
        enter: fake_enter,
        begin_generation: noop_managed_play_transition,
        begin_exit: noop_managed_play_transition,
        exit: noop_managed_play_transition,
        free: fake_free,
    });
    world.insert_resource(acacia_scripting_core::ManagedScriptStore::new());
    install_test_script_dispatch_scope(&mut world);

    let type_id = acacia_scripting_core::ScriptTypeId(script_type_id_from_name(SCRIPT_NAME));
    let mut script_types = acacia_scripting_core::ScriptTypeMap::new();
    script_types.register(
        type_id,
        SCRIPT_NAME.to_string(),
        TEST_LAYOUT_FINGERPRINT,
        acacia_scripting_core::CallbackMask::NONE,
    );
    script_types.register_field_blob(type_id, 16, 16, 16);
    world.insert_resource(script_types);

    let mut field_map = acacia_script_cs::field_map::FieldMapResource::from_entries(vec![
        acacia_scripting_core::field_map::seal_script_layout_fingerprint(
            acacia_scripting_core::field_map::FieldBlobEntry {
                network_schema_id: 0,
                type_id: type_id.0,
                layout_fingerprint: 0,
                blob_size: 16,
                blob_alignment: 16,
                fields: vec![acacia_script_cs::field_map::FieldEntry {
                    replication: Default::default(),
                    type_tag: acacia_script_cs::field_map::FIELD_TAG_ASSET_REF,
                    ecs_offset: 0,
                    name: "MusicLoop".to_string(),
                }],
                dynamic_fields: Vec::new(),
                default_blob: vec![0; 16],
                dynamic_defaults: Vec::new(),
            },
        )
        .expect("seal canonical v1 field-map fixture"),
    ]);
    field_map.register_name(SCRIPT_NAME.to_string(), type_id.0);
    world.insert_resource(field_map);

    install_test_managed_lifecycle_dispatcher(&mut world);

    let entity = world.spawn();
    world.register_component::<acacia_scripting_core::PendingScriptFields>("PendingScriptFields");
    let mut pending = acacia_scripting_core::PendingScriptFields::default();
    pending.insert_authored_fields(
        SCRIPT_NAME.to_string(),
        test_authored_fields(&[(
            "MusicLoop",
            acacia_scripting_core::field_tlv::AuthoredValue::Str(ASSET_ID.to_owned()),
        )]),
    );
    world.add_component(entity, pending);

    let report = attach_pending_managed_scripts_report(&mut world);

    assert_eq!(report.attempted, 1);
    assert_eq!(report.attached, 1);
    assert_eq!(report.failed, 0);
    assert_eq!(
        FREED_RESPONSE_HANDLE.load(Ordering::SeqCst),
        0,
        "successfully adopted handles must be claimed before freeing the enter response"
    );
    assert!(
        world
            .get_component::<acacia_scripting_core::PendingScriptFields>(entity)
            .is_none(),
        "pending script fields must still be consumed after attach"
    );
    let expected = uuid::Uuid::parse_str(ASSET_ID).unwrap();
    let store = world.resource::<acacia_scripting_core::ManagedScriptStore>();
    let blob = store
        .get(entity, type_id)
        .expect("attach must materialize managed script storage")
        .fixed_fields();
    assert_eq!(
        blob,
        expected.as_bytes(),
        "authored fields must hydrate directly into managed script storage"
    );
}

#[test]
fn attach_pending_managed_scripts_reports_unregistered_zero_created_as_missing_factory() {
    unsafe extern "C" fn fake_enter(
        _buf_ptr: *const u8,
        _buf_len: i32,
        _out_buf_ptr: *mut *mut u8,
        _out_buf_len: *mut i32,
    ) -> i32 {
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
    });
    world.insert_resource(acacia_scripting_core::ScriptTypeMap::new());
    install_test_script_dispatch_scope(&mut world);

    let entity = world.spawn();
    let entity_bits = (entity.generation() as u64) << 32 | entity.index() as u64;
    world.register_component::<acacia_scripting_core::PendingScriptFields>("PendingScriptFields");
    let mut pending = acacia_scripting_core::PendingScriptFields::default();
    pending.insert_authored_fields(
        "Game.Scripts.Spawned".to_string(),
        empty_test_authored_fields(),
    );
    world.add_component(entity, pending);

    let report = attach_pending_managed_scripts_report(&mut world);
    assert_eq!(report.attempted, 1);
    assert_eq!(report.attached, 0);
    assert_eq!(report.failed, 1);
    assert_eq!(
        report.missing_scripts, 1,
        "the empty registry confirms that the omitted script has no factory"
    );
    assert_eq!(report.attempted_names, vec!["Game.Scripts.Spawned"]);
    assert_eq!(
        report.failed_details,
        vec![format!(
            "Game.Scripts.Spawned on entity {entity_bits:#x}: no registered managed script factory"
        )]
    );
    assert!(
        world
            .get_component::<acacia_scripting_core::PendingScriptFields>(entity)
            .is_some()
    );
}

#[test]
fn attach_pending_managed_scripts_reports_missing_runtime_as_failed() {
    let mut world = acacia_ecs::World::new();
    let entity = world.spawn();
    let entity_bits = (entity.generation() as u64) << 32 | entity.index() as u64;
    world.register_component::<acacia_scripting_core::PendingScriptFields>("PendingScriptFields");
    let mut pending = acacia_scripting_core::PendingScriptFields::default();
    pending.insert_authored_fields(
        "Game.Scripts.ServerState".to_string(),
        empty_test_authored_fields(),
    );
    world.add_component(entity, pending);

    let report = attach_pending_managed_scripts_report(&mut world);

    assert_eq!(report.attempted, 1);
    assert_eq!(report.attached, 0);
    assert_eq!(report.failed, 1);
    assert_eq!(
        report.missing_scripts, 0,
        "an absent scripting runtime is an integrity failure, not a missing script"
    );
    assert_eq!(
        report.failed_details,
        vec![format!(
            "Game.Scripts.ServerState on entity {entity_bits:#x}: managed scripting runtime is unavailable"
        )]
    );
    assert!(
        world
            .get_component::<acacia_scripting_core::PendingScriptFields>(entity)
            .is_some()
    );
}

#[test]
fn attach_pending_managed_scripts_names_native_attach_failures() {
    use std::sync::atomic::{AtomicU64, Ordering};

    static FREED_RESPONSE_HANDLE: AtomicU64 = AtomicU64::new(u64::MAX);

    unsafe extern "C" fn fake_enter(
        buf_ptr: *const u8,
        _buf_len: i32,
        out_buf_ptr: *mut *mut u8,
        out_buf_len: *mut i32,
    ) -> i32 {
        // SAFETY: The host passes its encoded attach request, which starts with the 8 entity bits
        // of the first instance. The request is a byte buffer with no alignment promise, so the
        // bits are read unaligned.
        let entity_bits = unsafe { buf_ptr.cast::<u64>().read_unaligned() };
        let type_id = script_type_id_from_name("Game.Scripts.Spawned");
        let mut response = vec![0u8; 32];
        response[0..8].copy_from_slice(&entity_bits.to_le_bytes());
        response[8..16].copy_from_slice(&type_id.to_le_bytes());
        response[16..24].copy_from_slice(&1234u64.to_le_bytes());
        response[24..26].copy_from_slice(&0u16.to_le_bytes());
        let ptr = response.as_mut_ptr();
        std::mem::forget(response);
        // SAFETY: The host passes `&mut out_ptr` and `&mut out_len`, live locals aligned for `*mut
        // u8` and `i32`; the written pointer owns the leaked `vec![0u8; 32]` response, whose 32
        // bytes match the length written.
        unsafe {
            *out_buf_ptr = ptr;
            *out_buf_len = 32;
        }
        1
    }
    unsafe extern "C" fn fake_free(ptr: *mut u8) {
        if !ptr.is_null() {
            // SAFETY: The pointer the host frees is the leaked `vec![0u8; 32]` from `fake_enter`
            // above, freed exactly once. `vec![x; n]` has capacity exactly `n`, so both the 32-byte
            // read and `Vec::from_raw_parts(ptr, 32, 32)` match that allocation.
            unsafe {
                let bytes = std::slice::from_raw_parts(ptr, 32);
                FREED_RESPONSE_HANDLE.store(
                    u64::from_le_bytes(bytes[16..24].try_into().unwrap()),
                    Ordering::SeqCst,
                );
                drop(Vec::from_raw_parts(ptr, 32, 32));
            }
        }
    }

    FREED_RESPONSE_HANDLE.store(u64::MAX, Ordering::SeqCst);
    let mut world = acacia_ecs::World::new();
    world.insert_resource(acacia_script_cs::dispatch::ManagedPlayDispatcher {
        enter: fake_enter,
        begin_generation: noop_managed_play_transition,
        begin_exit: noop_managed_play_transition,
        exit: noop_managed_play_transition,
        free: fake_free,
    });
    install_test_script_dispatch_scope(&mut world);
    install_test_managed_lifecycle_dispatcher(&mut world);

    let entity = world.spawn();
    let entity_bits = (entity.generation() as u64) << 32 | entity.index() as u64;
    let type_id =
        acacia_scripting_core::ScriptTypeId(script_type_id_from_name("Game.Scripts.Spawned"));
    let mut script_types = acacia_scripting_core::ScriptTypeMap::new();
    script_types.register(
        type_id,
        "Game.Scripts.Spawned".to_string(),
        TEST_LAYOUT_FINGERPRINT,
        acacia_scripting_core::CallbackMask::NONE,
    );
    world.insert_resource(script_types);
    let mut store = acacia_scripting_core::ManagedScriptStore::new();
    store
        .insert(
            entity,
            type_id,
            acacia_scripting_core::ManagedScriptEntry::new(
                acacia_scripting_core::ScriptSlot::new(
                    acacia_scripting_core::GCHandle(999),
                    entity_bits,
                    acacia_scripting_core::CallbackMask::NONE,
                ),
                Vec::new(),
            ),
            0,
        )
        .unwrap();
    world.insert_resource(store);
    world.register_component::<acacia_scripting_core::PendingScriptFields>("PendingScriptFields");
    let mut pending = acacia_scripting_core::PendingScriptFields::default();
    pending.insert_authored_fields(
        "Game.Scripts.Spawned".to_string(),
        empty_test_authored_fields(),
    );
    world.add_component(entity, pending);

    let report = attach_pending_managed_scripts_report(&mut world);
    assert_eq!(report.attempted, 1);
    assert_eq!(report.attached, 0);
    assert_eq!(report.failed, 1);
    assert_eq!(
        FREED_RESPONSE_HANDLE.load(Ordering::SeqCst),
        1234,
        "rejected handles must remain unclaimed so managed response cleanup releases them"
    );
    assert_eq!(
        report.failed_details,
        vec![format!(
            "Game.Scripts.Spawned on entity {entity_bits:#x}: AlreadyExists: entity already has a script of this type"
        )]
    );
    assert!(
        world
            .get_component::<acacia_scripting_core::PendingScriptFields>(entity)
            .is_some()
    );
}
