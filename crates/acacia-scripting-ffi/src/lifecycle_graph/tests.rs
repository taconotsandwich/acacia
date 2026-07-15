use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use acacia_app::App;
use acacia_scripting_core::ffi::world_ptr;
use acacia_scripting_core::managed_lifecycle::{
    ManagedLifecycleDescriptor, ManagedLifecycleRegistry, MANAGED_SCRIPT_STATE_DOMAIN,
};
use acacia_scripting_core::script_host::{CallbackMask, GCHandle, ScriptTypeId};
use acacia_scripting_core::script_packet::{
    DispatchPhaseEntry, DispatchPhaseRecord, Opcode, PacketHeader, PacketStatus, PacketView,
    ScriptStorageEpoch, PACKET_FLAG_RESPONSE, PACKET_HEADER_BYTES, PHASE_ENTRY_FLAG_INVOKE,
    PHASE_ENTRY_FLAG_START,
};
use acacia_scripting_core::script_slot::ScriptSlot;
use acacia_scripting_core::{
    ManagedScriptEntry, ManagedScriptStore, ScriptDispatcher, ScriptTypeMap,
};

use super::*;

static TEST_LOCK: Mutex<()> = Mutex::new(());
static CALLS: Mutex<Vec<(u64, u32, bool)>> = Mutex::new(Vec::new());
static ACTIVE: AtomicUsize = AtomicUsize::new(0);
static MAX_ACTIVE: AtomicUsize = AtomicUsize::new(0);

unsafe extern "C" fn capture_dispatch(packet_ptr: *mut u8, packet_len: u32) -> u32 {
    let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
    let request_header = match PacketView::decode_request(packet) {
        Ok(request) => request.header(),
        Err(_) => return u32::from(PacketStatus::InvalidPacket),
    };
    if request_header.opcode == Opcode::DispatchPhase {
        let entries = {
            let request = match PacketView::decode_request(packet) {
                Ok(request) => request,
                Err(_) => return u32::from(PacketStatus::InvalidPacket),
            };
            let phase = match request.records::<DispatchPhaseRecord>(
                request.header().records_offset,
                request.header().record_count,
                "phase",
            ) {
                Ok(records) if records.len() == 1 => records[0],
                _ => return u32::from(PacketStatus::InvalidPacket),
            };
            match request.records::<DispatchPhaseEntry>(
                phase.entries_offset,
                phase.entry_count,
                "entries",
            ) {
                Ok(entries) => entries,
                Err(_) => return u32::from(PacketStatus::InvalidPacket),
            }
        };
        let world_available = world_ptr::with_world(|_| ()).is_some();
        let active = ACTIVE.fetch_add(1, Ordering::AcqRel) + 1;
        MAX_ACTIVE.fetch_max(active, Ordering::AcqRel);
        std::thread::sleep(Duration::from_millis(2));
        {
            let mut calls = CALLS.lock().unwrap_or_else(|error| error.into_inner());
            for entry in entries {
                calls.push((entry.script_type_id, entry.flags, world_available));
            }
        }
        ACTIVE.fetch_sub(1, Ordering::AcqRel);
    }
    packet.fill(0);
    PacketHeader {
        opcode: request_header.opcode,
        flags: PACKET_FLAG_RESPONSE,
        status: PacketStatus::Ok,
        used_bytes: PACKET_HEADER_BYTES as u32,
        required_bytes: PACKET_HEADER_BYTES as u32,
        record_count: 0,
        records_offset: 0,
        payload_offset: 0,
        payload_length: 0,
        request_id: request_header.request_id,
        transaction_id: 0,
        storage_epoch: request_header.storage_epoch,
    }
    .encode(packet)
    .unwrap();
    u32::from(PacketStatus::Ok)
}

fn reset_capture() {
    CALLS
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clear();
    ACTIVE.store(0, Ordering::Release);
    MAX_ACTIVE.store(0, Ordering::Release);
}

fn register_type(app: &mut App, type_id: ScriptTypeId, mask: CallbackMask, declared: bool) {
    if app.world.get_resource::<ScriptTypeMap>().is_none() {
        app.world.insert_resource(ScriptTypeMap::new());
    }
    app.world.resource_mut::<ScriptTypeMap>().register(
        type_id,
        format!("Game.Script{}", type_id.0),
        0x97d6_34c2_e8ab_1000 | type_id.0,
        mask,
    );
    if declared {
        let key = acacia_ecs::LogicalAccessKey::new(MANAGED_SCRIPT_STATE_DOMAIN, type_id.0);
        for callback_bit in [
            CallbackMask::CB_START,
            CallbackMask::CB_UPDATE,
            CallbackMask::CB_FIXED,
            CallbackMask::CB_LATE,
        ] {
            if mask.has(callback_bit) {
                app.world
                    .resource_mut::<ManagedLifecycleRegistry>()
                    .register(
                        type_id,
                        callback_bit,
                        ManagedLifecycleDescriptor::declared(Vec::new(), vec![key]).unwrap(),
                    )
                    .unwrap();
            }
        }
    }
}

fn attach(app: &mut App, type_id: ScriptTypeId, handle: u64) {
    let entity = app.world.spawn();
    let bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
    let mask = app
        .world
        .resource::<ScriptTypeMap>()
        .callback_mask(type_id)
        .unwrap();
    app.world
        .resource_mut::<ManagedScriptStore>()
        .insert(
            entity,
            type_id,
            ManagedScriptEntry::new(ScriptSlot::new(GCHandle(handle), bits, mask), Vec::new()),
            0,
        )
        .unwrap();
}

fn app_with_dispatcher() -> App {
    let mut app = App::new();
    app.add_plugin(crate::ScriptingPlugin);
    app.world.resource_mut::<ScriptDispatcher>().dispatch_packet = Some(capture_dispatch);
    assert!(app.world.resource::<ScriptStorageEpoch>().get() != 0);
    app
}

#[test]
fn start_wave_precedes_update_and_declared_nodes_overlap() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    reset_capture();
    let mut app = app_with_dispatcher();
    let mask = CallbackMask(CallbackMask::CB_START | CallbackMask::CB_UPDATE);
    register_type(&mut app, ScriptTypeId(1), mask, true);
    register_type(&mut app, ScriptTypeId(2), mask, true);
    register_type(&mut app, ScriptTypeId(3), mask, false);
    attach(&mut app, ScriptTypeId(1), 11);
    attach(&mut app, ScriptTypeId(2), 22);
    attach(&mut app, ScriptTypeId(3), 33);
    reconcile_managed_lifecycle_graph(&mut app);

    rayon::ThreadPoolBuilder::new()
        .num_threads(4)
        .build()
        .unwrap()
        .install(|| app.update());

    let calls = CALLS
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    let first_update = calls
        .iter()
        .position(|(_, flags, _)| flags & PHASE_ENTRY_FLAG_INVOKE != 0)
        .unwrap();
    assert!(calls[..first_update]
        .iter()
        .all(|(_, flags, _)| flags & PHASE_ENTRY_FLAG_START != 0));
    assert_eq!(
        calls
            .iter()
            .filter(|(_, flags, _)| flags & PHASE_ENTRY_FLAG_START != 0)
            .count(),
        3
    );
    assert!(calls
        .iter()
        .filter(|(type_id, _, _)| *type_id <= 2)
        .all(|(_, _, world_available)| !world_available));
    assert!(calls
        .iter()
        .filter(|(type_id, _, _)| *type_id == 3)
        .all(|(_, _, world_available)| *world_available));
    assert!(MAX_ACTIVE.load(Ordering::Acquire) >= 2);
    assert!(app
        .world
        .resource::<ManagedScriptStore>()
        .iter()
        .all(|(_, _, entry)| entry.slot().is_started()));
}

#[test]
fn declared_graph_sustains_many_type_batches_without_world_access() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    reset_capture();
    let mut app = app_with_dispatcher();
    let mask = CallbackMask(CallbackMask::CB_UPDATE);
    for type_value in 1..=64 {
        let type_id = ScriptTypeId(type_value);
        register_type(&mut app, type_id, mask, true);
        for instance in 0..16 {
            attach(&mut app, type_id, type_value * 100 + instance + 1);
        }
    }
    reconcile_managed_lifecycle_graph(&mut app);
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(4)
        .build()
        .unwrap();
    pool.install(|| {
        for _ in 0..12 {
            app.update();
        }
    });

    let calls = CALLS.lock().unwrap_or_else(|error| error.into_inner());
    assert_eq!(calls.len(), 64 * 16 * 12);
    assert!(calls.iter().all(|(_, _, world_available)| !world_available));
    assert!(MAX_ACTIVE.load(Ordering::Acquire) >= 2);
}
