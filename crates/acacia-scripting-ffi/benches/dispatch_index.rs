use acacia_app::LaunchValues;
use acacia_app::engine::{LaunchKey, LaunchValuesState};
use acacia_benchmark_support::criterion_parameterized_cases;
use acacia_core::engine::EntityBits;
use acacia_ecs::{Disabled, World};
use acacia_ffi_abi::slice_mut;
use acacia_scripting_core::dispatch::ScriptDispatcher;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{enter_deferred, exit_deferred};
use acacia_scripting_core::script_packet::{
    PACKET_FLAG_RESPONSE, PACKET_HEADER_BYTES, PacketHeader, PacketStatus, ScriptStorageEpoch,
};
use acacia_scripting_core::script_slot::ScriptSlot;
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use acacia_scripting_core::{ManagedScriptEntry, ManagedScriptStore};
use acacia_scripting_ffi::ffi::launch_values::acacia_launch_values_get;
use acacia_scripting_ffi::systems::{
    ScriptDispatchIndex, script_active_transitions, script_fixed_update, script_late_update, script_update,
};
use criterion::{Criterion, criterion_main};
use {
    acacia_script_fields::reference_table::GCHandle,
    acacia_scripting_core::script_host::{CallbackMask, ScriptTypeId},
};

const LAYOUT_FINGERPRINT: u64 = 0x4e94_468a_bdc2_fba1;

unsafe extern "C" fn complete_packet(packet_ptr: *mut u8, packet_len: u32) -> u32 {
    // SAFETY: the dispatcher passes its own packet buffer as `packet_len` initialized bytes
    // and touches it only after this callback returns.
    let packet = unsafe { slice_mut(packet_ptr, packet_len) }.expect("benchmark packet buffer");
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

fn dispatch_world(script_count: usize, sample_seed: u64) -> World {
    let mut world = World::new();
    let script_type_id = ScriptTypeId::from_raw_unchecked(1);
    let mut type_map = ScriptTypeMap::new();
    type_map.register(
        script_type_id,
        "DispatchBenchmark".to_owned(),
        LAYOUT_FINGERPRINT ^ sample_seed,
        CallbackMask(CallbackMask::CB_UPDATE),
    );
    world.insert_resource(type_map);
    world.insert_resource(ManagedScriptStore::new());
    world.insert_resource(ScriptStorageEpoch::default());
    let mut dispatcher = ScriptDispatcher::new();
    dispatcher.dispatch_packet = Some(complete_packet);
    world.insert_resource(dispatcher);

    for index in 0..script_count {
        let entity = world.spawn();
        let entity_bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
        let mut slot = ScriptSlot::new(
            GCHandle(sample_seed.wrapping_add(u64::try_from(index).expect("benchmark handle") + 1)),
            entity_bits,
            CallbackMask(CallbackMask::CB_UPDATE),
        );
        slot.started = 1;
        world
            .resource_mut::<ManagedScriptStore>()
            .insert(entity, script_type_id, ManagedScriptEntry::new(slot, Vec::new()), 0)
            .expect("benchmark script slot");
        acacia_scripting_core::managed_component::attach(&mut world, entity, script_type_id, true);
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

fn mixed_dispatch_world(entity_count: usize, sample_seed: u64) -> World {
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

    let mut type_map = ScriptTypeMap::new();
    for type_index in 0..TYPE_COUNT {
        type_map.register(
            ScriptTypeId::from_raw_unchecked(100 + u64::try_from(type_index).expect("benchmark type index")),
            format!("MixedDispatchBenchmark{type_index}"),
            LAYOUT_FINGERPRINT ^ sample_seed,
            mixed_callback_mask(type_index),
        );
    }
    world.insert_resource(type_map);
    world.insert_resource(ManagedScriptStore::new());
    world.insert_resource(ScriptStorageEpoch::default());
    let mut dispatcher = ScriptDispatcher::new();
    dispatcher.dispatch_packet = Some(complete_packet);
    world.insert_resource(dispatcher);

    let mut next_handle = sample_seed;
    let mut expected_slots = 0usize;
    for entity_index in 0..entity_count {
        let entity = world.spawn();
        let entity_bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
        let combination = COMBINATIONS[entity_index % COMBINATIONS.len()];
        for &type_index in combination {
            let script_type_id =
                ScriptTypeId::from_raw_unchecked(100 + u64::try_from(type_index).expect("benchmark type index"));
            let mut slot = ScriptSlot::new(GCHandle(next_handle), entity_bits, mixed_callback_mask(type_index));
            slot.started = 1;
            world
                .resource_mut::<ManagedScriptStore>()
                .insert(entity, script_type_id, ManagedScriptEntry::new(slot, Vec::new()), 0)
                .expect("mixed benchmark script slot");
            acacia_scripting_core::managed_component::attach(&mut world, entity, script_type_id, true);
            next_handle += 1;
            expected_slots += 1;
        }
        if entity_index % 7 == 0 {
            world.set_active(entity, false);
        }
    }

    script_active_transitions(&mut world);
    script_update(&mut world, 1.0 / 60.0);
    script_fixed_update(&mut world, 1.0 / 60.0);
    script_late_update(&mut world, 1.0 / 60.0);
    assert_eq!(world.resource::<ScriptDispatchIndex>().len(), expected_slots);
    world
}

fn bench_native_dispatch_index(c: &mut Criterion<acacia_benchmark_support::Instructions>, sample_seed: u64) {
    let mut group = c.benchmark_group("script_dispatch_index_native_stub");
    criterion_parameterized_cases!(
        group,
        [
            ("scripting-rs.dispatch.native-update.128", 128_usize),
            ("scripting-rs.dispatch.native-update.1024", 1_024_usize),
            ("scripting-rs.dispatch.native-update.8192", 8_192_usize),
        ],
        |b, &script_count| {
            let mut world = dispatch_world(script_count, sample_seed);
            b.iter(|| script_update(&mut world, 1.0 / 60.0));
        },
    );
    group.finish();
}

fn bench_mixed_native_dispatch(c: &mut Criterion<acacia_benchmark_support::Instructions>, sample_seed: u64) {
    let mut group = c.benchmark_group("script_dispatch_mixed_product");
    criterion_parameterized_cases!(
        group,
        [
            ("scripting-rs.dispatch.mixed-frame.64", 64_usize),
            ("scripting-rs.dispatch.mixed-frame.256", 256_usize),
            ("scripting-rs.dispatch.mixed-frame.1024", 1_024_usize),
        ],
        |b, &entity_count| {
            let mut world = mixed_dispatch_world(entity_count, sample_seed);
            b.iter(|| {
                script_active_transitions(&mut world);
                script_update(&mut world, 1.0 / 60.0);
                script_fixed_update(&mut world, 1.0 / 60.0);
                script_late_update(&mut world, 1.0 / 60.0);
            });
        },
    );
    group.finish();
}

/// Scripts that read one value of a resource through the export C# calls.
fn bench_resource_read(c: &mut Criterion<acacia_benchmark_support::Instructions>) {
    let mut values = LaunchValues::default();
    for key in ["net.listen", "net.connect", "net.port", "player.name"] {
        LaunchValuesState::of_mut(&mut values).set(LaunchKey::new(key).expect("a valid key"), "127.0.0.1:40123");
    }
    let mut world = World::new();
    world.insert_resource(values);
    let key = "net.port";
    let mut group = c.benchmark_group("script_resource_read");
    criterion_parameterized_cases!(
        group,
        [
            ("scripting-rs.resource-read.immediate.1024", false),
            ("scripting-rs.resource-read.deferred.1024", true),
        ],
        |b, &deferred| {
            enter_world(&mut world, |_| {
                if deferred {
                    enter_deferred();
                }
                b.iter(|| {
                    let mut out = [0_u8; 32];
                    for _ in 0..1024 {
                        // SAFETY: Both pointers and lengths are those of live arrays.
                        let length = unsafe {
                            acacia_launch_values_get(key.as_ptr(), key.len() as i32, out.as_mut_ptr(), out.len() as i32)
                        };
                        assert_eq!(length, 15);
                    }
                    out
                });
                if deferred {
                    exit_deferred();
                }
            })
            .expect("no world is bound");
        },
    );
    group.finish();
}

fn benchmark_suite(c: &mut Criterion<acacia_benchmark_support::Instructions>) {
    let samples = acacia_benchmark_support::BenchmarkSamples::require(&["sample-core"])
        .expect("core sample must be valid before scripting benchmarks run");
    let sample_seed = samples.workload_seed("sample-core").unwrap();
    bench_native_dispatch_index(c, sample_seed);
    bench_mixed_native_dispatch(c, sample_seed);
    bench_resource_read(c);
}

acacia_benchmark_support::instruction_group!(benches, benchmark_suite);
criterion_main!(benches);
