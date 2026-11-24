use std::cell::{Cell, RefCell};

use acacia_ecs::World;

use super::super::*;
use crate::script_packet::{
    DispatchCollisionEntry, DispatchContactPoint2D, DispatchContactPoint3D, DispatchControlRecord,
    DispatchPhaseEntry, DispatchPhaseRecord, DispatchTriggerEntry, Opcode, PACKET_FLAG_FATAL,
    PACKET_FLAG_RESPONSE, PHASE_ENTRY_FLAG_INVOKE, PacketHeader, PacketStatus, PacketView,
    RetirementIdentity, ScriptDispatchControl, ScriptStorageEpoch,
};

#[derive(Default)]
pub(super) struct Capture {
    pub(super) methods: Vec<(crate::script_packet::DispatchMethodEntry, Vec<u8>)>,
    pub(super) capacities: Vec<usize>,
    pub(super) headers: Vec<PacketHeader>,
    pub(super) phases: Vec<(DispatchPhaseRecord, Vec<DispatchPhaseEntry>)>,
    pub(super) controls: Vec<Vec<DispatchControlRecord>>,
    pub(super) collision_3d: Vec<(Vec<DispatchCollisionEntry>, Vec<DispatchContactPoint3D>)>,
    pub(super) collision_2d: Vec<(Vec<DispatchCollisionEntry>, Vec<DispatchContactPoint2D>)>,
    pub(super) triggers: Vec<(ScriptDispatchControl, Vec<DispatchTriggerEntry>)>,
    pub(super) retirements: Vec<(u64, Vec<RetirementIdentity>)>,
}

thread_local! {
    pub(super) static CAPTURE: RefCell<Capture> = RefCell::new(Capture::default());
    pub(super) static FATAL_RESPONSE: Cell<bool> = const { Cell::new(false) };
    pub(super) static CLEANED_SERIAL: Cell<u64> = const { Cell::new(0) };
}

pub(super) static CONCURRENT_EPOCHS: std::sync::Mutex<Vec<u64>> = std::sync::Mutex::new(Vec::new());

pub(super) unsafe extern "C" fn mock_dispatch(packet_ptr: *mut u8, packet_len: u32) -> u32 {
    // SAFETY: `mock_dispatch` is reached two ways: as the `ScriptDispatcher` that `world()`
    // installs, called by `managed_dispatch::invoke` with `state.packet` (sized by
    // `ensure_capacity` to at most `MAX_PACKET_BYTES`, request encoded) and its full length, or
    // forwarded by `nested_dispatch` with that same pointer and length. Either way the buffer is
    // initialized, writable, and borrowed only here.
    let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
    let request = {
        let view = PacketView::decode_request(packet).expect("valid reverse request");
        let header = view.header();
        if header.opcode == Opcode::DispatchPhase {
            let phase = view
                .records::<DispatchPhaseRecord>(header.records_offset, header.record_count, "phase")
                .expect("phase record")[0];
            let entries = view
                .records::<DispatchPhaseEntry>(
                    phase.entries_offset,
                    phase.entry_count,
                    "phase entries",
                )
                .expect("phase entries");
            CAPTURE.with(|capture| capture.borrow_mut().phases.push((phase, entries)));
        } else if header.opcode == Opcode::DispatchControl {
            let controls = view
                .records::<DispatchControlRecord>(
                    header.records_offset,
                    header.record_count,
                    "controls",
                )
                .expect("control records");
            capture_control_payloads(&view, &controls);
            CAPTURE.with(|capture| capture.borrow_mut().controls.push(controls));
        }
        header
    };
    CAPTURE.with(|capture| {
        let mut capture = capture.borrow_mut();
        capture.capacities.push(packet.len());
        capture.headers.push(request);
    });

    let fatal = FATAL_RESPONSE.with(Cell::get);
    packet.fill(0);
    if fatal {
        crate::script_fatal::report(crate::script_fatal::EngineAccessFatal {
            violation: crate::script_fatal::EngineAccessViolation::DetachedScript,
            entity_bits: 0x1234,
            script_type_id: 0x5678,
            message: "fatal context from aggregate dispatch".to_owned(),
        });
        let detail = b"fatal managed test response";
        packet[PACKET_HEADER_BYTES..PACKET_HEADER_BYTES + detail.len()].copy_from_slice(detail);
        let used = u32::try_from(PACKET_HEADER_BYTES + detail.len()).unwrap();
        PacketHeader {
            opcode: request.opcode,
            flags: PACKET_FLAG_RESPONSE | PACKET_FLAG_FATAL,
            status: PacketStatus::FatalManaged,
            used_bytes: used,
            required_bytes: used,
            record_count: 0,
            records_offset: 0,
            payload_offset: PACKET_HEADER_BYTES as u32,
            payload_length: detail.len() as u32,
            request_id: request.request_id,
            transaction_id: 0,
            storage_epoch: request.storage_epoch,
        }
        .encode(packet)
        .unwrap();
        return u32::from(PacketStatus::FatalManaged);
    }

    write_ok_response(packet, request)
}

fn capture_control_payloads(view: &PacketView<'_>, controls: &[DispatchControlRecord]) {
    for control in controls {
        match control.control {
            ScriptDispatchControl::InvokeMethod => {
                let entry = view
                    .records::<crate::script_packet::DispatchMethodEntry>(
                        control.entries_offset,
                        control.entry_count,
                        "method entries",
                    )
                    .unwrap()[0];
                let arguments = view
                    .byte_range(
                        entry.arguments_offset,
                        entry.arguments_length,
                        "method arguments",
                    )
                    .unwrap()
                    .to_vec();
                CAPTURE.with(|capture| capture.borrow_mut().methods.push((entry, arguments)));
            }
            ScriptDispatchControl::Collision3D => {
                let entries = view
                    .records::<DispatchCollisionEntry>(
                        control.entries_offset,
                        control.entry_count,
                        "3D collision entries",
                    )
                    .expect("3D collision entries");
                let contacts = entries
                    .iter()
                    .flat_map(|entry| {
                        view.records::<DispatchContactPoint3D>(
                            entry.contacts_offset,
                            entry.contacts_count,
                            "3D contacts",
                        )
                        .expect("3D contacts")
                    })
                    .collect();
                CAPTURE.with(|capture| {
                    capture.borrow_mut().collision_3d.push((entries, contacts));
                });
            }
            ScriptDispatchControl::Collision2D => {
                let entries = view
                    .records::<DispatchCollisionEntry>(
                        control.entries_offset,
                        control.entry_count,
                        "2D collision entries",
                    )
                    .expect("2D collision entries");
                let contacts = entries
                    .iter()
                    .flat_map(|entry| {
                        view.records::<DispatchContactPoint2D>(
                            entry.contacts_offset,
                            entry.contacts_count,
                            "2D contacts",
                        )
                        .expect("2D contacts")
                    })
                    .collect();
                CAPTURE.with(|capture| {
                    capture.borrow_mut().collision_2d.push((entries, contacts));
                });
            }
            ScriptDispatchControl::Trigger3D | ScriptDispatchControl::Trigger2D => {
                let entries = view
                    .records::<DispatchTriggerEntry>(
                        control.entries_offset,
                        control.entry_count,
                        "trigger entries",
                    )
                    .expect("trigger entries");
                CAPTURE.with(|capture| {
                    capture
                        .borrow_mut()
                        .triggers
                        .push((control.control, entries));
                });
            }
            ScriptDispatchControl::RetireReferences => {
                let entries = view
                    .records::<RetirementIdentity>(
                        control.entries_offset,
                        control.entry_count,
                        "retirement entries",
                    )
                    .expect("retirement entries");
                CAPTURE.with(|capture| {
                    capture
                        .borrow_mut()
                        .retirements
                        .push((control.context_entity_bits, entries));
                });
            }
            _ => {}
        }
    }
}

pub(super) fn write_ok_response(packet: &mut [u8], request: PacketHeader) -> u32 {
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

pub(super) unsafe extern "C" fn concurrent_dispatch(packet_ptr: *mut u8, packet_len: u32) -> u32 {
    // SAFETY: `concurrent_dispatch` is the `ScriptDispatcher` each worker world installs, so only
    // `managed_dispatch::invoke` calls it, with that world's own `state.packet` (sized by
    // `ensure_capacity`, request encoded) and its full length; workers never share a packet, so
    // this borrow is exclusive.
    let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
    let request = PacketView::decode_request(packet)
        .expect("valid concurrent reverse request")
        .header();
    CONCURRENT_EPOCHS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .push(request.storage_epoch);
    write_ok_response(packet, request)
}

pub(super) fn world() -> World {
    crate::script_fatal::clear();
    CAPTURE.with(|capture| *capture.borrow_mut() = Capture::default());
    FATAL_RESPONSE.with(|fatal| fatal.set(false));
    CLEANED_SERIAL.with(|serial| serial.set(0));
    let mut world = World::new();
    world.insert_resource(ScriptDispatcher {
        dispatch_packet: Some(mock_dispatch),
    });
    world.insert_resource(ScriptStorageEpoch::default());
    world.insert_resource(ManagedDispatchState::default());
    world.insert_resource(ManagedDispatchTransactionCleanup::new(|world, serial| {
        assert_eq!(
            world.resource::<ActiveManagedDispatchSerial>().get(),
            serial
        );
        CLEANED_SERIAL.with(|cleaned| cleaned.set(serial));
    }));
    world
}

pub(super) fn phase_entry(index: u64) -> DispatchPhaseEntry {
    DispatchPhaseEntry {
        gc_handle: index + 1,
        entity_bits: index + 101,
        script_type_id: index + 201,
        flags: PHASE_ENTRY_FLAG_INVOKE,
        fixed_blob: Default::default(),
    }
}

pub(super) fn contact_3d(seed: f32) -> DispatchContactPoint3D {
    DispatchContactPoint3D {
        position_x: seed,
        position_y: seed + 1.0,
        position_z: seed + 2.0,
        normal_x: seed + 3.0,
        normal_y: seed + 4.0,
        normal_z: seed + 5.0,
        penetration: seed + 6.0,
        impulse: seed + 7.0,
    }
}

pub(super) fn contact_2d(seed: f32) -> DispatchContactPoint2D {
    DispatchContactPoint2D {
        position_x: seed,
        position_y: seed + 1.0,
        normal_x: seed + 2.0,
        normal_y: seed + 3.0,
        penetration: seed + 4.0,
        impulse: seed + 5.0,
    }
}

pub(super) fn retirement(index: usize) -> RetirementIdentity {
    let identity = index as u64 + 1;
    RetirementIdentity {
        table_owner_id: 1,
        reference_id: identity,
        concrete_type_id: 2,
        layout_id: 3,
        gc_handle: identity,
        reason: 4,
    }
}
