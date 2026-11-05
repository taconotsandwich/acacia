use acacia_ecs::World;
use acacia_scripting_core::dispatch::ScriptDispatcher;
use acacia_scripting_core::ffi::world_ptr::enter_world_ptr;
use acacia_scripting_core::managed_dispatch::ManagedDispatchState;
use acacia_scripting_core::script_host::CallbackMask;
use acacia_scripting_core::script_packet::{
    PACKET_FLAG_RESPONSE, PACKET_HEADER_BYTES, PacketHeader, PacketStatus, ScriptStorageEpoch,
};
use acacia_scripting_core::{
    FfiEntity, FfiGCHandle, FfiScriptTypeId, ManagedScriptStore, StatusCode,
};
use acacia_scripting_ffi::ffi::script::{
    acacia_script_attach, acacia_script_detach, acacia_script_register_type,
};
use acacia_scripting_ffi::systems::{ScriptDispatchIndex, script_update};

const SCRIPT_COUNT: usize = 256;
const SCRIPT_TYPE_ID: FfiScriptTypeId = FfiScriptTypeId(0x7072_6f64_7563_7469);
const LAYOUT_FINGERPRINT: u64 = 0xb6f0_2ce1_8325_0b1d;

unsafe extern "C" fn complete_dispatch_packet(packet_ptr: *mut u8, packet_len: u32) -> u32 {
    let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
    let request = PacketHeader::decode(packet).expect("production invariant request header");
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
    .expect("production invariant response header");
    u32::from(PacketStatus::Ok)
}

fn crossing_count(world: &World) -> u64 {
    world.resource::<ManagedDispatchState>().crossing_count()
}

#[test]
fn production_ffi_attachment_adds_one_component_per_instance_and_phase_dispatch_is_batched() {
    let mut world = World::new();
    let entities = (0..SCRIPT_COUNT).map(|_| world.spawn()).collect::<Vec<_>>();
    let mut dispatcher = ScriptDispatcher::new();
    dispatcher.dispatch_packet = Some(complete_dispatch_packet);
    world.insert_resource(dispatcher);
    world.insert_resource(ScriptStorageEpoch::default());

    let type_name = "ProductionInvariantScript";
    {
        let _world = enter_world_ptr(&mut world as *mut World)
            .expect("script registration must enter the production FFI context");
        let status = unsafe {
            acacia_script_register_type(
                SCRIPT_TYPE_ID,
                LAYOUT_FINGERPRINT,
                type_name.as_ptr(),
                type_name.len() as i32,
                CallbackMask::CB_START | CallbackMask::CB_UPDATE,
            )
        };
        assert_eq!(status, StatusCode::Ok);
    }

    script_update(&mut world, 1.0 / 60.0);
    assert!(world.resource::<ScriptDispatchIndex>().is_empty());

    let structural_epoch = world.structural_epoch();
    let registered_components = world.component_registry().iter().count();
    let initial_crossings = crossing_count(&world);

    {
        let _world = enter_world_ptr(&mut world as *mut World)
            .expect("script attachment must enter the production FFI context");
        for (index, entity) in entities.iter().copied().enumerate() {
            assert_eq!(
                acacia_script_attach(
                    FfiEntity::from(entity),
                    SCRIPT_TYPE_ID,
                    FfiGCHandle(index as u64 + 1),
                ),
                StatusCode::Ok
            );
        }
    }

    assert_eq!(
        world.structural_epoch(),
        structural_epoch + SCRIPT_COUNT as u64,
        "attachment moves each entity into its script type's component once"
    );
    assert_eq!(
        world.component_registry().iter().count(),
        registered_components + 1,
        "the script type's component registers on its first attachment"
    );
    assert_eq!(world.resource::<ScriptDispatchIndex>().len(), SCRIPT_COUNT);
    assert_eq!(
        crossing_count(&world),
        initial_crossings + SCRIPT_COUNT as u64,
        "attachment lifecycle currently uses one control crossing per instance"
    );

    script_update(&mut world, 1.0 / 60.0);

    assert_eq!(
        world.structural_epoch(),
        structural_epoch + SCRIPT_COUNT as u64,
        "Update must not move any entity"
    );
    assert_eq!(
        crossing_count(&world),
        initial_crossings + SCRIPT_COUNT as u64 + 1,
        "all script instances must share one Update crossing"
    );
    assert!(
        world
            .resource::<ManagedScriptStore>()
            .iter()
            .all(|(_, _, entry)| entry.slot().is_started())
    );

    {
        let _world = enter_world_ptr(&mut world as *mut World)
            .expect("script detachment must enter the production FFI context");
        for entity in entities {
            assert_eq!(
                acacia_script_detach(FfiEntity::from(entity), SCRIPT_TYPE_ID),
                StatusCode::Ok
            );
        }
    }

    assert_eq!(
        world.structural_epoch(),
        structural_epoch + SCRIPT_COUNT as u64 * 2,
        "detachment moves each entity out of its script type's component once"
    );
    assert_eq!(
        world.component_registry().iter().count(),
        registered_components + 1,
        "detachment leaves the script type's component registered"
    );
    assert!(world.resource::<ScriptDispatchIndex>().is_empty());
    assert!(world.resource::<ManagedScriptStore>().is_empty());
    assert_eq!(
        crossing_count(&world),
        initial_crossings + SCRIPT_COUNT as u64 * 2 + 1,
        "detachment lifecycle currently uses one control crossing per instance"
    );
}
