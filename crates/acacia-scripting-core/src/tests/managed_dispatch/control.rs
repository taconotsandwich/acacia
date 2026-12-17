use super::super::*;
use super::support::{CAPTURE, CLEANED_SERIAL, retirement, world};
use crate::script_packet::{
    DispatchControlRecord, PACKET_HEADER_BYTES, RetirementIdentity, ScriptDispatchControl, WireRecord,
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
    assert!(world.get_resource::<ActiveManagedDispatchSerial>().is_none());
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
    assert_eq!(exact_world.resource::<ManagedDispatchState>().crossing_count(), 1);
    CAPTURE.with(|capture| {
        let capture = capture.borrow();
        assert_eq!(capture.retirements.len(), 1);
        assert_eq!(capture.retirements[0].0, 17);
        assert_eq!(capture.retirements[0].1, exact);
        assert_eq!(capture.headers[0].record_count, 1);
        assert_eq!(
            capture.headers[0].used_bytes as usize,
            PACKET_HEADER_BYTES + DispatchControlRecord::SIZE + exact.len() * RetirementIdentity::SIZE
        );
    });

    let overflow = (0..=MAX_RETIREMENT_ENTRIES_PER_PACKET)
        .map(retirement)
        .collect::<Vec<_>>();
    let mut overflow_world = world();
    assert!(dispatch_reference_retirements(&mut overflow_world, 23, &overflow,));
    assert_eq!(overflow_world.resource::<ManagedDispatchState>().crossing_count(), 2);
    CAPTURE.with(|capture| {
        let capture = capture.borrow();
        assert_eq!(capture.retirements.len(), 2);
        assert_eq!(capture.retirements[0].0, 23);
        assert_eq!(capture.retirements[1].0, 23);
        assert_eq!(capture.headers.len(), 2);
        assert_ne!(capture.headers[0].storage_epoch, 0);
        assert!(capture.headers[1].storage_epoch >= capture.headers[0].storage_epoch);
        assert_eq!(capture.retirements[0].1.len(), MAX_RETIREMENT_ENTRIES_PER_PACKET);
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
fn ui_dispatch_preserves_the_batch_and_returns_the_outcome_word() {
    let mut world = world();
    let payload = vec![4, 5, 6, 7, 8];
    assert_eq!(dispatch_ui_event(&mut world, payload.clone()), Some(3));
    CAPTURE.with(|capture| assert_eq!(capture.borrow().ui_events, [payload]));
    assert_eq!(world.resource::<ManagedDispatchState>().crossing_count(), 1);
}

#[test]
fn gc_handle_release_carries_each_handle_as_one_entry() {
    let mut world = world();
    let handles = vec![0x0000_0001_0000_0003, 0x0000_0002_0000_0007];
    assert!(dispatch_controls(
        &mut world,
        &[DispatchControlBatch::ReleaseGCHandles {
            handles: handles.clone(),
        }],
    ));

    CAPTURE.with(|capture| {
        let capture = capture.borrow();
        let control = capture.controls[0][0];
        assert_eq!(control.control, ScriptDispatchControl::ReleaseGCHandles);
        assert_eq!(control.entry_count, 2);
        assert_eq!(control.context_entity_bits, 0);
        assert_eq!(capture.gc_handle_releases, [handles]);
        assert_eq!(
            capture.headers[0].used_bytes as usize,
            PACKET_HEADER_BYTES + DispatchControlRecord::SIZE + 2 * 8
        );
    });
}
