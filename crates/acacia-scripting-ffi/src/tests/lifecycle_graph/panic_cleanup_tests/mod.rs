use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use acacia_app::App;
use acacia_core::Entity;
use acacia_ecs::{FixedTimestep, Phase, Resource};
use acacia_scripting_core::ffi::world_ptr;
use acacia_scripting_core::managed_dispatch::{DispatchControlBatch, dispatch_or_defer_controls};
use acacia_scripting_core::script_commands::{self, CoreCommand};
use acacia_scripting_core::script_packet::{
    DispatchControlRecord, Opcode, PACKET_FLAG_RESPONSE, PACKET_HEADER_BYTES, PacketHeader,
    PacketStatus, PacketView, ScriptDispatchControl,
};
use acacia_scripting_core::script_slot::ScriptSlot;
use acacia_scripting_core::{
    ManagedScriptEntry, ManagedScriptStore, ScriptDispatcher, ScriptTypeMap,
};
use {
    acacia_script_fields::reference_table::GCHandle,
    acacia_scripting_core::script_host::{CallbackMask, ScriptTypeId},
};

use super::reconcile_managed_lifecycle_graph;

const TYPE_ID: ScriptTypeId = ScriptTypeId(0xace5);
static ENQUEUE_ONCE: AtomicBool = AtomicBool::new(false);
static CALLBACK_FAILED: AtomicBool = AtomicBool::new(false);
static TARGET_BITS: AtomicU64 = AtomicU64::new(0);
static STALE_CONTROL_CROSSINGS: AtomicUsize = AtomicUsize::new(0);

#[derive(Default)]
struct StaleWorldCommandRuns(usize);

impl Resource for StaleWorldCommandRuns {}

unsafe extern "C" fn enqueue_dispatch(packet_ptr: *mut u8, packet_len: u32) -> u32 {
    // SAFETY: this mock is only installed as `ScriptDispatcher::dispatch_packet`, and the native
    // crossings call it with the non-null pointer and exact length of their own packet Vec, held by
    // `&mut` for the call, so the slice covers initialized, writable bytes exclusive to this
    // callback; u8 needs no alignment.
    let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
    let request = match PacketView::decode_request(packet) {
        Ok(request) => request.header(),
        Err(_) => return u32::from(PacketStatus::InvalidPacket),
    };
    if request.opcode == Opcode::DispatchControl {
        let view = PacketView::decode_request(packet).expect("validated packet");
        for control in view
            .records::<DispatchControlRecord>(
                request.records_offset,
                request.record_count,
                "controls",
            )
            .unwrap()
        {
            if control.control == ScriptDispatchControl::EntityDestroyed {
                STALE_CONTROL_CROSSINGS.fetch_add(1, Ordering::AcqRel);
            }
        }
    }
    if request.opcode == Opcode::DispatchPhase
        && ENQUEUE_ONCE.swap(false, Ordering::AcqRel)
        && world_ptr::with_world_mut(enqueue_stale_work).is_none()
    {
        CALLBACK_FAILED.store(true, Ordering::Release);
    }
    write_ok_response(packet, request)
}

fn enqueue_stale_work(world: &mut acacia_ecs::World) {
    let target_bits = TARGET_BITS.load(Ordering::Acquire);
    let target = Entity::new(target_bits as u32, (target_bits >> 32) as u32);
    dispatch_or_defer_controls(
        world,
        vec![DispatchControlBatch::EntityDestroyed {
            entity_bits: target_bits,
        }],
    );
    script_commands::push_command(CoreCommand::Despawn(target));
    script_commands::push_world_command(|world| {
        world.resource_mut::<StaleWorldCommandRuns>().0 += 1;
    });
    struct StaleDomainCommand;
    crate::domain_commands::register_domain_command::<StaleDomainCommand>(|world, _| {
        world.resource_mut::<StaleWorldCommandRuns>().0 += 1;
    });
    crate::domain_commands::push_domain_command(StaleDomainCommand);
}

fn write_ok_response(packet: &mut [u8], request: PacketHeader) -> u32 {
    packet.fill(0);
    PacketHeader {
        opcode: request.opcode,
        flags: PACKET_FLAG_RESPONSE,
        status: PacketStatus::Ok,
        used_bytes: PACKET_HEADER_BYTES as u32,
        required_bytes: PACKET_HEADER_BYTES as u32,
        record_count: 0,
        records_offset: 0,
        payload_offset: 0,
        payload_length: 0,
        request_id: request.request_id,
        transaction_id: 0,
        storage_epoch: request.storage_epoch,
    }
    .encode(packet)
    .expect("test response must fit");
    u32::from(PacketStatus::Ok)
}

#[test]
fn schedule_panic_discards_every_script_queue_before_the_next_run() {
    ENQUEUE_ONCE.store(true, Ordering::Release);
    CALLBACK_FAILED.store(false, Ordering::Release);
    STALE_CONTROL_CROSSINGS.store(0, Ordering::Release);

    let mut app = App::new();
    app.add_plugin(crate::ScriptingPlugin);
    app.world.resource_mut::<ScriptDispatcher>().dispatch_packet = Some(enqueue_dispatch);
    app.world.insert_resource(StaleWorldCommandRuns::default());
    let mut fixed = FixedTimestep::with_fixed_delta(0.02);
    fixed.delta_secs = 0.02;
    app.world.insert_resource(fixed);

    let target = app.world.spawn();
    TARGET_BITS.store(entity_bits(target), Ordering::Release);
    attach_fixed_script(&mut app);
    reconcile_managed_lifecycle_graph(&mut app);

    let panic_once = Arc::new(AtomicBool::new(true));
    app.add_exclusive_system_to_set(Phase::FixedUpdate, "panic-after-managed", {
        let panic_once = Arc::clone(&panic_once);
        move |_| {
            if panic_once.swap(false, Ordering::AcqRel) {
                panic!("scheduled lifecycle tail panic");
            }
        }
    });
    app.schedule.configure_set_order(
        Phase::FixedUpdate,
        "acacia::managed::FixedUpdate::order::0",
        "panic-after-managed",
    );
    app.schedule.configure_set_order(
        Phase::FixedUpdate,
        "panic-after-managed",
        "acacia::managed::fixed::finish",
    );

    let payload = catch_unwind(AssertUnwindSafe(|| app.update()))
        .expect_err("the lifecycle tail system must panic");

    assert_eq!(
        payload.downcast_ref::<&str>().copied(),
        Some("scheduled lifecycle tail panic")
    );
    assert!(!CALLBACK_FAILED.load(Ordering::Acquire));
    assert!(!app.world.resource::<FixedTimestep>().in_fixed_update);
    assert!(script_commands::take_commands().is_empty());
    assert!(crate::domain_commands::take_domain_commands().is_empty());

    app.update();

    assert!(app.world.is_alive(target));
    assert_eq!(app.world.resource::<StaleWorldCommandRuns>().0, 0);
    assert_eq!(STALE_CONTROL_CROSSINGS.load(Ordering::Acquire), 0);
}

fn attach_fixed_script(app: &mut App) {
    let mask = CallbackMask(CallbackMask::CB_FIXED);
    let mut types = ScriptTypeMap::new();
    types.register(TYPE_ID, "Game.FixedPanic".to_owned(), 0x51, mask);
    app.world.insert_resource(types);
    let entity = app.world.spawn();
    let mut slot = ScriptSlot::new(GCHandle(1), entity_bits(entity), mask);
    slot.started = 1;
    app.world
        .resource_mut::<ManagedScriptStore>()
        .insert(
            entity,
            TYPE_ID,
            ManagedScriptEntry::new(slot, Vec::new()),
            0,
        )
        .expect("fixed script attachment must be unique");
    acacia_scripting_core::managed_component::attach(&mut app.world, entity, TYPE_ID, true);
    app.world
        .resource_mut::<ManagedScriptStore>()
        .set_lifecycle_active(entity, TYPE_ID, true)
        .unwrap();
}

fn entity_bits(entity: Entity) -> u64 {
    (u64::from(entity.generation()) << 32) | u64::from(entity.index())
}
