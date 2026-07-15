use std::panic::{catch_unwind, AssertUnwindSafe};

use super::super::*;
use super::support::{phase_entry, world, CAPTURE, CLEANED_SERIAL, FATAL_RESPONSE};
use crate::script_packet::ScriptDispatchPhase;

#[test]
fn phase_request_uses_one_crossing_and_whole_tail_payload() {
    let mut world = world();
    let entries = vec![phase_entry(0), phase_entry(1)];

    assert!(dispatch_phase(
        &mut world,
        ScriptDispatchPhase::Update,
        0.25,
        &entries,
    ));

    let state = world.resource::<ManagedDispatchState>();
    assert_eq!(state.crossing_count(), 1);
    assert!(world
        .get_resource::<ActiveManagedDispatchSerial>()
        .is_none());
    CLEANED_SERIAL.with(|serial| assert_ne!(serial.get(), 0));
    CAPTURE.with(|capture| {
        let capture = capture.borrow();
        assert_eq!(capture.headers.len(), 1);
        assert_eq!(capture.headers[0].payload_offset, 96);
        assert_eq!(capture.headers[0].payload_length, 64);
        assert_eq!(capture.phases[0].1, entries);
        assert_eq!(capture.phases[0].0.delta_seconds, 0.25);
    });
}

#[test]
fn small_packet_after_large_packet_crosses_only_small_capacity() {
    let mut world = world();
    let entries = (0..512).map(phase_entry).collect::<Vec<_>>();
    dispatch_phase(&mut world, ScriptDispatchPhase::Update, 0.0, &entries);
    let after_large = world.resource::<ManagedDispatchState>().crossing_bytes();

    dispatch_phase(&mut world, ScriptDispatchPhase::LateUpdate, 0.0, &[]);

    let state = world.resource::<ManagedDispatchState>();
    assert_eq!(state.crossing_count(), 2);
    assert_eq!(
        state.crossing_bytes() - after_large,
        MIN_REVERSE_CAPACITY as u64
    );
    CAPTURE.with(|capture| {
        let capture = capture.borrow();
        assert!(capture.capacities[0] > MIN_REVERSE_CAPACITY);
        assert_eq!(capture.capacities[1], MIN_REVERSE_CAPACITY);
    });
}

#[test]
fn caught_fatal_preserves_state_and_next_dispatch_advances_serials() {
    let mut world = world();
    FATAL_RESPONSE.with(|fatal| fatal.set(true));

    let result = catch_unwind(AssertUnwindSafe(|| {
        dispatch_phase(
            &mut world,
            ScriptDispatchPhase::Update,
            0.0,
            &[phase_entry(0)],
        );
    }));

    assert!(result.is_err());
    assert!(!crate::script_fatal::is_pending());
    CAPTURE.with(|capture| assert_eq!(capture.borrow().headers.len(), 1));
    assert!(world
        .get_resource::<ActiveManagedDispatchSerial>()
        .is_none());
    CLEANED_SERIAL.with(|serial| assert_ne!(serial.get(), 0));
    assert_eq!(world.resource::<ManagedDispatchState>().crossing_count(), 1);

    FATAL_RESPONSE.with(|fatal| fatal.set(false));
    dispatch_phase(
        &mut world,
        ScriptDispatchPhase::Update,
        0.0,
        &[phase_entry(1)],
    );
    assert!(!crate::script_fatal::is_pending());

    assert_eq!(world.resource::<ManagedDispatchState>().crossing_count(), 2);
    CAPTURE.with(|capture| {
        let capture = capture.borrow();
        assert_eq!(
            capture
                .headers
                .iter()
                .map(|header| header.request_id)
                .collect::<Vec<_>>(),
            vec![1, 2]
        );
        assert_eq!(
            capture
                .phases
                .iter()
                .map(|(phase, _)| phase.dispatch_serial)
                .collect::<Vec<_>>(),
            vec![1, 2]
        );
    });
    assert!(world
        .get_resource::<ActiveManagedDispatchSerial>()
        .is_none());
}
