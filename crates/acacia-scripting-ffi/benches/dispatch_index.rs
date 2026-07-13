use std::alloc::Layout;

use acacia_core::ComponentTypeId;
use acacia_ecs::World;
use acacia_scripting_core::dispatch::ScriptDispatcher;
use acacia_scripting_core::script_host::{CallbackMask, GCHandle, ScriptTypeId};
use acacia_scripting_core::script_packet::{
    PacketHeader, PacketStatus, ScriptStorageEpoch, PACKET_FLAG_RESPONSE, PACKET_HEADER_BYTES,
};
use acacia_scripting_core::script_slot::ScriptSlot;
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use acacia_scripting_ffi::systems::{script_update, ScriptDispatchIndex};
use criterion::{criterion_group, criterion_main, BenchmarkId, Criterion};

const LAYOUT_FINGERPRINT: u64 = 0x4e94_468a_bdc2_fba1;

unsafe extern "C" fn complete_packet(packet_ptr: *mut u8, packet_len: u32) -> u32 {
    let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
    let request = PacketHeader::decode(packet).expect("benchmark request header");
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
    .expect("benchmark response header");
    u32::from(PacketStatus::Ok)
}

fn dispatch_world(script_count: usize) -> World {
    let mut world = World::new();
    let component_id = ComponentTypeId::next_dynamic();
    world.component_registry_mut().register_by_id(
        component_id,
        Layout::new::<ScriptSlot>(),
        None,
        None,
        "DispatchBenchmarkSlot",
    );
    let script_type_id = ScriptTypeId(1);
    let mut type_map = ScriptTypeMap::new();
    type_map.register(
        script_type_id,
        "DispatchBenchmark".to_owned(),
        LAYOUT_FINGERPRINT,
        CallbackMask(CallbackMask::CB_UPDATE),
        component_id,
    );
    world.insert_resource(type_map);
    world.insert_resource(ScriptStorageEpoch::default());
    let mut dispatcher = ScriptDispatcher::new();
    dispatcher.dispatch_packet = Some(complete_packet);
    world.insert_resource(dispatcher);

    for index in 0..script_count {
        let entity = world.spawn();
        let entity_bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
        let mut slot = ScriptSlot::new(
            GCHandle(u64::try_from(index).expect("benchmark handle") + 1),
            entity_bits,
            CallbackMask(CallbackMask::CB_UPDATE),
        );
        slot.started = 1;
        unsafe {
            world
                .add_component_by_id(
                    entity,
                    component_id,
                    (&slot as *const ScriptSlot).cast::<u8>(),
                    std::mem::size_of::<ScriptSlot>(),
                )
                .expect("benchmark script slot");
        }
    }
    script_update(&mut world, 1.0 / 60.0);
    assert_eq!(world.resource::<ScriptDispatchIndex>().len(), script_count);
    world
}

fn bench_native_dispatch_index(c: &mut Criterion) {
    let mut group = c.benchmark_group("script_dispatch_index_native_stub");
    for script_count in [128, 1_024, 8_192] {
        let mut world = dispatch_world(script_count);
        group.bench_with_input(
            BenchmarkId::new("steady_update", script_count),
            &script_count,
            |b, _| b.iter(|| script_update(&mut world, 1.0 / 60.0)),
        );
    }
    group.finish();
}

criterion_group!(benches, bench_native_dispatch_index);
criterion_main!(benches);
