use super::*;

const PENDING_DESTROY_SCRIPT_NAME: &str = "Game.Scripts.PendingDestroy";

static PENDING_DESTROY_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
static PENDING_DESTROY_TYPE_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static PENDING_DESTROY_MODE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
static PENDING_DESTROY_AWAKE_COUNT: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);
static PENDING_DESTROY_ENABLE_COUNT: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);
static PENDING_DESTROY_DISABLE_COUNT: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);
static PENDING_DESTROY_DESTROY_COUNT: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);
static PENDING_DESTROY_STATUS: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(u32::MAX);
static PENDING_DESTROY_CALLBACK_SAW_ALIVE: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
static PENDING_DESTROY_CONTROL_ORDER: std::sync::Mutex<Vec<u8>> = std::sync::Mutex::new(Vec::new());

unsafe extern "C" fn pending_destroy_enter(
    buf_ptr: *const u8,
    buf_len: i32,
    out_buf_ptr: *mut *mut u8,
    out_buf_len: *mut i32,
) -> i32 {
    use std::sync::atomic::Ordering;

    // SAFETY: The host attach path passes `buffer.as_ptr()` and `buffer.len()` of its live request
    // `Vec<u8>`, which outlives this call, so `buf_len` initialized bytes are readable at
    // `buf_ptr`; the slice is only read.
    let request = unsafe { std::slice::from_raw_parts(buf_ptr, buf_len as usize) };
    let entity_bits = u64::from_le_bytes(request[0..8].try_into().unwrap());
    let mut response = Box::new([0u8; 32]);
    response[0..8].copy_from_slice(&entity_bits.to_le_bytes());
    response[8..16].copy_from_slice(&PENDING_DESTROY_TYPE_ID.load(Ordering::SeqCst).to_le_bytes());
    response[16..24].copy_from_slice(&0xD35A_0001u64.to_le_bytes());
    response[24..26].copy_from_slice(&acacia_scripting_core::CallbackMask::ALL.0.to_le_bytes());
    // SAFETY: Both out-pointers are the host's `&mut out_ptr` and `&mut out_len` locals, live and
    // aligned for `*mut u8` and `i32`. The written pointer owns a leaked `Box<[u8; 32]>`, matching
    // the length 32 and the free below.
    unsafe {
        out_buf_ptr.write(Box::into_raw(response).cast::<u8>());
        out_buf_len.write(32);
    }
    1
}

unsafe extern "C" fn pending_destroy_free(ptr: *mut u8) {
    if !ptr.is_null() {
        // SAFETY: The host passes `play.free` exactly the pointer `pending_destroy_enter` wrote,
        // once, after reading the response. That pointer came from `Box::into_raw` of a `Box<[u8;
        // 32]>`, so rebuilding the same type releases it with its original layout.
        unsafe {
            drop(Box::from_raw(ptr.cast::<[u8; 32]>()));
        }
    }
}

/// # Safety
///
/// `packet_ptr` must point to `packet_len` writable bytes that hold a valid
/// request packet.
unsafe extern "C" fn pending_destroy_dispatch_packet(packet_ptr: *mut u8, packet_len: u32) -> u32 {
    use acacia_scripting_core::script_packet::{
        DispatchControlRecord, DispatchLifecycleEntry, Opcode, PacketView, ScriptDispatchControl,
    };
    use std::sync::atomic::Ordering;

    // SAFETY: the caller passes `packet_len` writable bytes at `packet_ptr`.
    let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
    let request = {
        let view = PacketView::decode_request(packet).expect("valid pending-destroy dispatch");
        let request = view.header();
        assert_eq!(request.opcode, Opcode::DispatchControl);
        let controls = view
            .records::<DispatchControlRecord>(
                request.records_offset,
                request.record_count,
                "pending-destroy controls",
            )
            .expect("pending-destroy controls");
        for control in controls {
            let (order, count, mode) = match control.control {
                ScriptDispatchControl::Awake => (1, &PENDING_DESTROY_AWAKE_COUNT, 1),
                ScriptDispatchControl::Enable => (2, &PENDING_DESTROY_ENABLE_COUNT, 2),
                ScriptDispatchControl::Disable => (3, &PENDING_DESTROY_DISABLE_COUNT, 0),
                ScriptDispatchControl::Destroy => (4, &PENDING_DESTROY_DESTROY_COUNT, 0),
                ScriptDispatchControl::EntityDestroyed => {
                    PENDING_DESTROY_CONTROL_ORDER.lock().unwrap().push(5);
                    continue;
                }
                _ => continue,
            };
            PENDING_DESTROY_CONTROL_ORDER.lock().unwrap().push(order);
            let entries = view
                .records::<DispatchLifecycleEntry>(
                    control.entries_offset,
                    control.entry_count,
                    "pending-destroy lifecycle entries",
                )
                .expect("pending-destroy lifecycle entries");
            for entry in entries {
                count.fetch_add(1, Ordering::SeqCst);
                if PENDING_DESTROY_MODE.load(Ordering::SeqCst) == mode {
                    let entity = acacia_scripting_core::FfiEntity(entry.entity_bits);
                    let status = acacia_script_cs::ffi::node::acacia_node_destroy(entity);
                    PENDING_DESTROY_STATUS.store(status as u32, Ordering::SeqCst);
                    PENDING_DESTROY_CALLBACK_SAW_ALIVE.store(
                        acacia_scripting_core::ffi::entity::acacia_entity_is_alive(entity)
                            == acacia_scripting_core::FfiBool::TRUE,
                        Ordering::SeqCst,
                    );
                }
            }
        }
        request
    };
    crate::managed_scripts::test_support::write_test_dispatch_response(
        packet,
        request,
        acacia_scripting_core::script_packet::PacketStatus::Ok,
        false,
        "",
    )
}

fn run_pending_destroy_attach_case(mode: u8) {
    use std::sync::atomic::Ordering;

    let type_id = script_type_id_from_name(PENDING_DESTROY_SCRIPT_NAME);
    PENDING_DESTROY_TYPE_ID.store(type_id, Ordering::SeqCst);
    PENDING_DESTROY_MODE.store(mode, Ordering::SeqCst);
    PENDING_DESTROY_AWAKE_COUNT.store(0, Ordering::SeqCst);
    PENDING_DESTROY_ENABLE_COUNT.store(0, Ordering::SeqCst);
    PENDING_DESTROY_DISABLE_COUNT.store(0, Ordering::SeqCst);
    PENDING_DESTROY_DESTROY_COUNT.store(0, Ordering::SeqCst);
    PENDING_DESTROY_STATUS.store(u32::MAX, Ordering::SeqCst);
    PENDING_DESTROY_CALLBACK_SAW_ALIVE.store(false, Ordering::SeqCst);
    PENDING_DESTROY_CONTROL_ORDER.lock().unwrap().clear();

    let mut world = acacia_ecs::World::new();
    world.insert_resource(acacia_script_cs::dispatch::ManagedPlayDispatcher {
        enter: pending_destroy_enter,
        begin_generation: noop_managed_play_transition,
        begin_exit: noop_managed_play_transition,
        exit: noop_managed_play_transition,
        free: pending_destroy_free,
    });
    install_test_script_dispatch_scope(&mut world);
    let mut dispatcher = acacia_scripting_core::ScriptDispatcher::new();
    dispatcher.dispatch_packet = Some(pending_destroy_dispatch_packet);
    world.insert_resource(dispatcher);
    world.insert_resource(acacia_scripting_core::script_packet::ScriptStorageEpoch::default());
    world.insert_resource(acacia_scripting_core::managed_dispatch::ManagedDispatchState::default());
    world.insert_resource(acacia_scripting_core::ManagedScriptStore::new());
    acacia_script_cs::systems::install_script_teardown_observer(&mut world);

    let mut script_types = acacia_scripting_core::ScriptTypeMap::new();
    script_types.register(
        acacia_scripting_core::ScriptTypeId(type_id),
        PENDING_DESTROY_SCRIPT_NAME.to_owned(),
        TEST_LAYOUT_FINGERPRINT,
        acacia_scripting_core::CallbackMask::ALL,
    );
    world.insert_resource(script_types);

    let entity = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    acacia_scripting_core::PendingScriptFields::register(&mut world);
    let mut pending = acacia_scripting_core::PendingScriptFields::default();
    pending.insert_authored_fields(
        PENDING_DESTROY_SCRIPT_NAME.to_owned(),
        acacia_binary::binary_value::encode_table(&acacia_binary::Table::new()).unwrap(),
    );
    world.add_component(entity, pending);

    let report = attach_pending_managed_scripts_report(&mut world);

    assert_eq!(report.attempted, 1);
    assert_eq!(report.attached, 1);
    assert_eq!(report.failed, 0, "{:?}", report.failed_details);
    assert_eq!(
        PENDING_DESTROY_STATUS.load(Ordering::SeqCst),
        acacia_scripting_core::StatusCode::Ok as u32
    );
    assert!(PENDING_DESTROY_CALLBACK_SAW_ALIVE.load(Ordering::SeqCst));
    assert_eq!(PENDING_DESTROY_AWAKE_COUNT.load(Ordering::SeqCst), 1);
    assert_eq!(PENDING_DESTROY_ENABLE_COUNT.load(Ordering::SeqCst), 1);
    assert_eq!(PENDING_DESTROY_DISABLE_COUNT.load(Ordering::SeqCst), 1);
    assert_eq!(PENDING_DESTROY_DESTROY_COUNT.load(Ordering::SeqCst), 1);
    assert_eq!(
        PENDING_DESTROY_CONTROL_ORDER.lock().unwrap().as_slice(),
        [1, 2, 3, 4, 5]
    );
    assert!(
        !world.is_alive(entity),
        "the pending node destroy must flush after the managed attach callback"
    );
}

#[test]
fn pending_attach_node_destroy_stays_alive_through_awake_or_enable_then_flushes_once() {
    let _serial = PENDING_DESTROY_TEST_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    run_pending_destroy_attach_case(1);
    run_pending_destroy_attach_case(2);
}
