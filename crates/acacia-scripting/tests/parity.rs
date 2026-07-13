//! Parity test harness for the three runtime backends.
//!
//! Each scenario defines inputs and expected outputs. The same scenarios
//! are run against CoreCLR, NativeAOT, and (eventually) WASM AOT.

use proptest::prelude::*;

/// A parity test scenario.
#[derive(Debug, Clone)]
struct ParityScenario {
    name: &'static str,
    frames: u32,
    delta_time: f32,
    scripts_per_entity: u32,
    expected_start_calls: u32,
    expected_update_calls: u32,
}

const SCENARIOS: &[ParityScenario] = &[
    ParityScenario {
        name: "single_script_60_frames",
        frames: 60,
        delta_time: 1.0 / 60.0,
        scripts_per_entity: 1,
        expected_start_calls: 1,
        expected_update_calls: 60,
    },
    ParityScenario {
        name: "two_scripts_30_frames",
        frames: 30,
        delta_time: 1.0 / 60.0,
        scripts_per_entity: 2,
        expected_start_calls: 2,
        expected_update_calls: 60, // 2 scripts * 30 frames
    },
    ParityScenario {
        name: "single_frame",
        frames: 1,
        delta_time: 0.016,
        scripts_per_entity: 1,
        expected_start_calls: 1,
        expected_update_calls: 1,
    },
];

/// Verify scenarios are internally consistent.
#[test]
fn scenarios_are_valid() {
    for s in SCENARIOS {
        assert!(s.frames > 0, "{}: frames must be > 0", s.name);
        assert!(s.delta_time > 0.0, "{}: delta_time must be > 0", s.name);
        assert!(
            s.scripts_per_entity > 0,
            "{}: scripts_per_entity must be > 0",
            s.name
        );
        assert_eq!(
            s.expected_update_calls,
            s.frames * s.scripts_per_entity,
            "{}: update calls should be frames * scripts",
            s.name,
        );
        assert_eq!(
            s.expected_start_calls, s.scripts_per_entity,
            "{}: start calls should equal scripts_per_entity",
            s.name,
        );
    }
}

/// Run a scenario against the mock dispatcher (Rust-only, no .NET).
#[test]
fn mock_dispatcher_parity() {
    use std::sync::atomic::{AtomicU32, Ordering};

    use acacia_scripting_core::script_packet::{
        DispatchPhaseEntry, DispatchPhaseRecord, Opcode, PacketHeader, PacketStatus, PacketView,
        ScriptDispatchPhase, ScriptStorageEpoch, PACKET_FLAG_RESPONSE, PACKET_HEADER_BYTES,
        PHASE_ENTRY_FLAG_INVOKE, PHASE_ENTRY_FLAG_START,
    };

    static START: AtomicU32 = AtomicU32::new(0);
    static UPDATE: AtomicU32 = AtomicU32::new(0);

    unsafe extern "C" fn dispatch_packet(packet_ptr: *mut u8, packet_len: u32) -> u32 {
        let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
        let request = {
            let view = PacketView::decode_request(packet).unwrap();
            let request = view.header();
            assert_eq!(request.opcode, Opcode::DispatchPhase);
            let phase = view
                .records::<DispatchPhaseRecord>(
                    request.records_offset,
                    request.record_count,
                    "parity phase",
                )
                .unwrap()[0];
            assert_eq!(phase.phase, ScriptDispatchPhase::Update);
            let entries = view
                .records::<DispatchPhaseEntry>(
                    phase.entries_offset,
                    phase.entry_count,
                    "parity phase entries",
                )
                .unwrap();
            for entry in &entries {
                if entry.flags & PHASE_ENTRY_FLAG_START != 0 {
                    START.fetch_add(1, Ordering::SeqCst);
                }
            }
            for entry in &entries {
                if entry.flags & PHASE_ENTRY_FLAG_INVOKE != 0 {
                    UPDATE.fetch_add(1, Ordering::SeqCst);
                }
            }
            request
        };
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
        .unwrap();
        u32::from(PacketStatus::Ok)
    }

    for scenario in SCENARIOS {
        START.store(0, Ordering::SeqCst);
        UPDATE.store(0, Ordering::SeqCst);

        let mut world = acacia_ecs::world::World::new();
        let mut dispatcher = acacia_scripting::dispatch::ScriptDispatcher::new();
        dispatcher.dispatch_packet = Some(dispatch_packet);
        world.insert_resource(dispatcher);
        world.insert_resource(ScriptStorageEpoch::default());
        world.insert_resource(acacia_scripting_core::ScriptTypeMap::new());

        let entity = world.spawn();
        let entity_bits = (entity.generation() as u64) << 32 | entity.index() as u64;

        for i in 0..scenario.scripts_per_entity {
            let script_type_id = acacia_scripting_core::script_host::ScriptTypeId(100 + i as u64);
            let gc_handle = acacia_scripting_core::script_host::GCHandle(200 + i as u64);
            let mask = acacia_scripting_core::script_host::CallbackMask::ALL;

            let comp_id = acacia_core::ComponentTypeId::next_dynamic();
            world.component_registry_mut().register_by_id(
                comp_id,
                std::alloc::Layout::new::<acacia_scripting_core::ScriptSlot>(),
                None,
                None,
                "ScriptSlot",
            );
            world
                .resource_mut::<acacia_scripting_core::ScriptTypeMap>()
                .register(
                    script_type_id,
                    format!("Script{i}"),
                    0xA11C_E000_0000_0000 | script_type_id.0,
                    mask,
                    comp_id,
                );

            let slot = acacia_scripting_core::ScriptSlot::new(gc_handle, entity_bits, mask);
            unsafe {
                let _ = world.add_component_by_id(
                    entity,
                    comp_id,
                    &slot as *const acacia_scripting_core::ScriptSlot as *const u8,
                    std::mem::size_of::<acacia_scripting_core::ScriptSlot>(),
                );
            }
        }

        for _ in 0..scenario.frames {
            acacia_scripting::systems::script_update(&mut world, scenario.delta_time);
        }

        assert_eq!(
            START.load(Ordering::SeqCst),
            scenario.expected_start_calls,
            "{}: start calls mismatch",
            scenario.name,
        );
        assert_eq!(
            UPDATE.load(Ordering::SeqCst),
            scenario.expected_update_calls,
            "{}: update calls mismatch",
            scenario.name,
        );
    }
}

/// Cross-language hash parity: verify xxh64 reference vectors so that the
/// C# XxHash64 implementation and the Rust xxhash-rust crate agree.
///
/// The C# BehaviourRegistrationGenerator uses xxHash64 (seed=0) to derive
/// ScriptTypeId from a fully-qualified type name. The Rust side must produce
/// the same hash for the same input to look up registered types correctly.
#[test]
fn xxh64_empty_matches_reference_vector() {
    let hash = xxhash_rust::xxh64::xxh64(b"", 0);
    assert_eq!(
        hash, 0xEF46DB3751D8E999u64,
        "empty string xxh64 must match reference"
    );
}

#[test]
fn xxh64_single_byte_a_matches_reference_vector() {
    let hash = xxhash_rust::xxh64::xxh64(b"a", 0);
    assert_eq!(
        hash, 0xD24EC4F1A98C6E5Bu64,
        "single byte 'a' xxh64 must match reference"
    );
}

#[test]
fn xxh64_test_script_is_deterministic() {
    let hash1 = xxhash_rust::xxh64::xxh64(b"TestScript", 0);
    let hash2 = xxhash_rust::xxh64::xxh64(b"TestScript", 0);
    assert_eq!(hash1, hash2, "xxh64 must be deterministic");
    assert_ne!(hash1, 0, "xxh64 of TestScript must be non-zero");
}

#[test]
fn xxh64_different_names_produce_different_hashes() {
    let h1 = xxhash_rust::xxh64::xxh64(b"TestScript", 0);
    let h2 = xxhash_rust::xxh64::xxh64(b"OtherScript", 0);
    assert_ne!(h1, h2, "different type names must produce different hashes");
}

proptest! {
    #[test]
    fn handle_marshalling_proptest(val: u64) {
        // FfiEntity encodes as (generation << 32) | index. Any u64 must round-trip
        // losslessly through the Entity conversion path. FfiGCHandle is also verified
        // as a transparent u64 wrapper.
        let ffi = acacia_scripting::FfiEntity(val);

        let index = (val & 0xFFFF_FFFF) as u32;
        let generation = (val >> 32) as u32;

        let entity = acacia_core::Entity::new(index, generation);
        let round_tripped = acacia_scripting::FfiEntity::from(entity);

        prop_assert_eq!(
            ffi,
            round_tripped,
            "FfiEntity bits must survive Entity round-trip for val={:#018x}",
            val,
        );

        let gc = acacia_scripting::FfiGCHandle(val);
        prop_assert_eq!(
            gc.0,
            val,
            "FfiGCHandle must be a transparent u64 wrapper",
        );
    }
}
