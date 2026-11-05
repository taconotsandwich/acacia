use super::super::*;
use super::support::{CAPTURE, CLEANED_SERIAL, contact_2d, contact_3d, retirement, world};
use crate::script_packet::{
    DispatchContactPoint2D, DispatchContactPoint3D, DispatchControlRecord, DispatchTriggerEntry,
    PACKET_HEADER_BYTES, RetirementIdentity, ScriptDispatchControl, WireRecord,
};

#[test]
fn controls_in_one_callback_share_one_active_serial() {
    let mut world = world();
    dispatch_controls(
        &mut world,
        &[
            DispatchControlBatch::Empty(ScriptDispatchControl::BeginFrame),
            DispatchControlBatch::Empty(ScriptDispatchControl::PumpEvents),
            DispatchControlBatch::Empty(ScriptDispatchControl::EndFrame),
        ],
    );

    CAPTURE.with(|capture| {
        let capture = capture.borrow();
        let controls = &capture.controls[0];
        assert_eq!(controls.len(), 3);
        assert!(
            controls
                .iter()
                .all(|control| control.dispatch_serial == controls[0].dispatch_serial)
        );
        CLEANED_SERIAL.with(|serial| assert_eq!(serial.get(), controls[0].dispatch_serial));
    });
    assert!(
        world
            .get_resource::<ActiveManagedDispatchSerial>()
            .is_none()
    );
}

#[test]
fn entity_destroyed_control_carries_entity_context_without_entries() {
    let mut world = world();
    assert!(dispatch_controls(
        &mut world,
        &[DispatchControlBatch::EntityDestroyed {
            entity_bits: 0x0000_0002_0000_0001,
        }],
    ));

    CAPTURE.with(|capture| {
        let capture = capture.borrow();
        let control = capture.controls[0][0];
        assert_eq!(control.control, ScriptDispatchControl::EntityDestroyed);
        assert_eq!(control.entries_offset, 0);
        assert_eq!(control.entry_count, 0);
        assert_eq!(control.context_entity_bits, 0x0000_0002_0000_0001);
        CLEANED_SERIAL.with(|serial| assert_eq!(serial.get(), control.dispatch_serial));
    });
}

#[test]
fn retirement_dispatch_chunks_exactly_at_the_entry_limit() {
    let exact = (0..MAX_RETIREMENT_ENTRIES_PER_PACKET)
        .map(retirement)
        .collect::<Vec<_>>();
    let mut exact_world = world();
    assert!(dispatch_reference_retirements(&mut exact_world, 17, &exact));
    assert_eq!(
        exact_world
            .resource::<ManagedDispatchState>()
            .crossing_count(),
        1
    );
    CAPTURE.with(|capture| {
        let capture = capture.borrow();
        assert_eq!(capture.retirements.len(), 1);
        assert_eq!(capture.retirements[0].0, 17);
        assert_eq!(capture.retirements[0].1, exact);
        assert_eq!(capture.headers[0].record_count, 1);
        assert_eq!(
            capture.headers[0].used_bytes as usize,
            PACKET_HEADER_BYTES
                + DispatchControlRecord::SIZE
                + exact.len() * RetirementIdentity::SIZE
        );
    });

    let overflow = (0..=MAX_RETIREMENT_ENTRIES_PER_PACKET)
        .map(retirement)
        .collect::<Vec<_>>();
    let mut overflow_world = world();
    assert!(dispatch_reference_retirements(
        &mut overflow_world,
        23,
        &overflow,
    ));
    assert_eq!(
        overflow_world
            .resource::<ManagedDispatchState>()
            .crossing_count(),
        2
    );
    CAPTURE.with(|capture| {
        let capture = capture.borrow();
        assert_eq!(capture.retirements.len(), 2);
        assert_eq!(capture.retirements[0].0, 23);
        assert_eq!(capture.retirements[1].0, 23);
        assert_eq!(capture.headers.len(), 2);
        assert_ne!(capture.headers[0].storage_epoch, 0);
        assert!(capture.headers[1].storage_epoch >= capture.headers[0].storage_epoch);
        assert_eq!(
            capture.retirements[0].1.len(),
            MAX_RETIREMENT_ENTRIES_PER_PACKET
        );
        assert_eq!(capture.retirements[1].1.len(), 1);
        let captured = capture
            .retirements
            .iter()
            .flat_map(|(_, entries)| entries.iter().copied())
            .collect::<Vec<_>>();
        assert_eq!(captured, overflow);
    });
}

#[test]
fn physics_controls_pack_zero_and_nonzero_contacts_canonically_in_one_crossing() {
    let mut world = world();
    let contacts_3d = vec![contact_3d(1.0), contact_3d(10.0)];
    let contacts_2d = vec![contact_2d(20.0), contact_2d(30.0)];
    let trigger_3d = vec![
        DispatchTriggerEntry {
            gc_handle: 21,
            entity_bits: 22,
            other_entity_bits: 23,
            kind: 0,
        },
        DispatchTriggerEntry {
            gc_handle: 24,
            entity_bits: 25,
            other_entity_bits: 26,
            kind: 2,
        },
    ];
    let trigger_2d = vec![DispatchTriggerEntry {
        gc_handle: 31,
        entity_bits: 32,
        other_entity_bits: 33,
        kind: 1,
    }];

    dispatch_controls(
        &mut world,
        &[
            DispatchControlBatch::Collision3D {
                entries: vec![
                    DispatchCollisionBatchEntry {
                        gc_handle: 1,
                        entity_bits: 2,
                        other_entity_bits: 3,
                        contacts_count: 0,
                        impulse0: 4.0,
                        impulse1: 0.0,
                        kind: 0,
                    },
                    DispatchCollisionBatchEntry {
                        gc_handle: 5,
                        entity_bits: 6,
                        other_entity_bits: 7,
                        contacts_count: 2,
                        impulse0: 8.0,
                        impulse1: 0.0,
                        kind: 2,
                    },
                ],
                contacts: contacts_3d.clone(),
            },
            DispatchControlBatch::Collision2D {
                entries: vec![
                    DispatchCollisionBatchEntry {
                        gc_handle: 11,
                        entity_bits: 12,
                        other_entity_bits: 13,
                        contacts_count: 1,
                        impulse0: 14.0,
                        impulse1: 15.0,
                        kind: 1,
                    },
                    DispatchCollisionBatchEntry {
                        gc_handle: 16,
                        entity_bits: 17,
                        other_entity_bits: 18,
                        contacts_count: 1,
                        impulse0: 19.0,
                        impulse1: 20.0,
                        kind: 2,
                    },
                ],
                contacts: contacts_2d.clone(),
            },
            DispatchControlBatch::Trigger3D {
                entries: trigger_3d.clone(),
            },
            DispatchControlBatch::Trigger2D {
                entries: trigger_2d.clone(),
            },
        ],
    );

    assert_eq!(world.resource::<ManagedDispatchState>().crossing_count(), 1);
    CAPTURE.with(|capture| {
        let capture = capture.borrow();
        assert_control_offsets(&capture.controls[0]);
        assert_collision_3d(&capture.collision_3d[0], &contacts_3d);
        assert_collision_2d(&capture.collision_2d[0], &contacts_2d);
        assert_eq!(
            capture.triggers,
            vec![
                (ScriptDispatchControl::Trigger3D, trigger_3d),
                (ScriptDispatchControl::Trigger2D, trigger_2d),
            ]
        );
        let serial = capture.controls[0][0].dispatch_serial;
        assert!(
            capture.controls[0]
                .iter()
                .all(|control| control.dispatch_serial == serial)
        );
    });
}

fn assert_control_offsets(controls: &[DispatchControlRecord]) {
    CAPTURE.with(|capture| {
        let capture = capture.borrow();
        assert_eq!(capture.headers[0].payload_offset, 192);
        assert_eq!(capture.headers[0].payload_length, 400);
    });
    assert_eq!(controls[0].entries_offset, 192);
    assert_eq!(controls[1].entries_offset, 352);
    assert_eq!(controls[2].entries_offset, 496);
    assert_eq!(controls[3].entries_offset, 560);
}

fn assert_collision_3d(
    captured: &(
        Vec<crate::script_packet::DispatchCollisionEntry>,
        Vec<DispatchContactPoint3D>,
    ),
    contacts: &[DispatchContactPoint3D],
) {
    let (entries, captured_contacts) = captured;
    assert_eq!(entries[0].contacts_offset, 0);
    assert_eq!(entries[0].contacts_count, 0);
    assert_eq!(entries[1].contacts_offset, 288);
    assert_eq!(entries[1].contacts_count, 2);
    assert_eq!(entries[0].impulse1.to_bits(), 0);
    assert_eq!(entries[1].impulse1.to_bits(), 0);
    assert_eq!(captured_contacts, contacts);
}

fn assert_collision_2d(
    captured: &(
        Vec<crate::script_packet::DispatchCollisionEntry>,
        Vec<DispatchContactPoint2D>,
    ),
    contacts: &[DispatchContactPoint2D],
) {
    let (entries, captured_contacts) = captured;
    assert_eq!(entries[0].contacts_offset, 448);
    assert_eq!(entries[1].contacts_offset, 472);
    assert_eq!((entries[0].impulse0, entries[0].impulse1), (14.0, 15.0));
    assert_eq!((entries[1].impulse0, entries[1].impulse1), (19.0, 20.0));
    assert_eq!(captured_contacts, contacts);
}
