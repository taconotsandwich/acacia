use std::alloc::Layout;

use acacia_core::ComponentTypeId;
use acacia_ecs::{Disabled, DisabledByParent, World};
use acacia_scripting_core::dispatch::ScriptDispatcher;
use acacia_scripting_core::script_host::{CallbackMask, GCHandle, ScriptTypeId};
use acacia_scripting_core::script_packet::{
    PacketHeader, PacketStatus, ScriptStorageEpoch, PACKET_FLAG_RESPONSE, PACKET_HEADER_BYTES,
};
use acacia_scripting_core::script_slot::ScriptSlot;
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use acacia_scripting_ffi::systems::{
    script_active_transitions, script_fixed_update, script_late_update, script_update,
    ScriptDispatchIndex,
};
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

fn mixed_callback_mask(type_index: usize) -> CallbackMask {
    let bits = match type_index % 8 {
        0 => CallbackMask::CB_START | CallbackMask::CB_UPDATE,
        1 => CallbackMask::CB_FIXED,
        2 => CallbackMask::CB_LATE,
        3 => CallbackMask::CB_UPDATE | CallbackMask::CB_FIXED,
        4 => CallbackMask::CB_UPDATE | CallbackMask::CB_LATE,
        5 => CallbackMask::CB_FIXED | CallbackMask::CB_LATE,
        6 => CallbackMask::CB_ON_ENABLE | CallbackMask::CB_ON_DISABLE,
        7 => {
            CallbackMask::CB_UPDATE
                | CallbackMask::CB_FIXED
                | CallbackMask::CB_LATE
                | CallbackMask::CB_ON_ENABLE
                | CallbackMask::CB_ON_DISABLE
        }
        _ => unreachable!(),
    };
    CallbackMask(bits)
}

fn mixed_dispatch_world(entity_count: usize) -> World {
    const TYPE_COUNT: usize = 16;
    const COMBINATIONS: [&[usize]; 8] = [
        &[0],
        &[1, 2],
        &[3, 4, 5],
        &[6],
        &[7, 8],
        &[9, 10, 11],
        &[12, 13],
        &[14, 15, 0],
    ];

    let mut world = World::new();
    world.register_component::<Disabled>("Disabled");
    world.register_component::<DisabledByParent>("DisabledByParent");

    let mut type_map = ScriptTypeMap::new();
    let mut component_ids = Vec::with_capacity(TYPE_COUNT);
    for type_index in 0..TYPE_COUNT {
        let component_id = ComponentTypeId::next_dynamic();
        world.component_registry_mut().register_by_id(
            component_id,
            Layout::new::<ScriptSlot>(),
            None,
            None,
            "MixedDispatchBenchmarkSlot",
        );
        type_map.register(
            ScriptTypeId(100 + u64::try_from(type_index).expect("benchmark type index")),
            format!("MixedDispatchBenchmark{type_index}"),
            LAYOUT_FINGERPRINT,
            mixed_callback_mask(type_index),
            component_id,
        );
        component_ids.push(component_id);
    }
    world.insert_resource(type_map);
    world.insert_resource(ScriptStorageEpoch::default());
    let mut dispatcher = ScriptDispatcher::new();
    dispatcher.dispatch_packet = Some(complete_packet);
    world.insert_resource(dispatcher);

    let mut next_handle = 1u64;
    let mut expected_slots = 0usize;
    for entity_index in 0..entity_count {
        let entity = world.spawn();
        let entity_bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
        let combination = COMBINATIONS[entity_index % COMBINATIONS.len()];
        let mut slots = Vec::with_capacity(combination.len());
        for &type_index in combination {
            let mut slot = ScriptSlot::new(
                GCHandle(next_handle),
                entity_bits,
                mixed_callback_mask(type_index),
            );
            slot.started = 1;
            slots.push((type_index, slot));
            next_handle += 1;
            expected_slots += 1;
        }
        let components = slots
            .iter()
            .map(|(type_index, slot)| {
                (
                    component_ids[*type_index],
                    (slot as *const ScriptSlot).cast::<u8>(),
                    std::mem::size_of::<ScriptSlot>(),
                )
            })
            .collect::<Vec<_>>();
        unsafe {
            world
                .add_components_by_id(entity, &components)
                .expect("mixed benchmark script slots");
        }
        if entity_index % 7 == 0 {
            world.set_active(entity, false);
        }
    }

    script_active_transitions(&mut world);
    script_update(&mut world, 1.0 / 60.0);
    script_fixed_update(&mut world, 1.0 / 60.0);
    script_late_update(&mut world, 1.0 / 60.0);
    assert_eq!(
        world.resource::<ScriptDispatchIndex>().len(),
        expected_slots
    );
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

fn bench_mixed_native_dispatch(c: &mut Criterion) {
    let mut group = c.benchmark_group("script_dispatch_mixed_product");
    for entity_count in [64usize, 256, 1_024] {
        let mut world = mixed_dispatch_world(entity_count);
        group.bench_with_input(
            BenchmarkId::new("steady_full_frame", entity_count),
            &entity_count,
            |b, _| {
                b.iter(|| {
                    script_active_transitions(&mut world);
                    script_update(&mut world, 1.0 / 60.0);
                    script_fixed_update(&mut world, 1.0 / 60.0);
                    script_late_update(&mut world, 1.0 / 60.0);
                })
            },
        );
    }
    group.finish();
}

criterion_group!(
    benches,
    bench_native_dispatch_index,
    bench_mixed_native_dispatch
);
criterion_main!(benches);
