use super::*;

fn sample(violation: EngineAccessViolation) -> EngineAccessFatal {
    EngineAccessFatal {
        violation,
        entity_bits: 0x2_0000_0007,
        script_type_id: 0xdead_beef,
        message: "PlayerController touched dead node storage".to_owned(),
    }
}

#[test]
fn report_then_take_roundtrips_and_clears() {
    clear();
    assert!(!is_pending());

    report(sample(EngineAccessViolation::DeadEntity));
    assert!(is_pending());

    let taken = take().expect("a fatal was reported");
    assert_eq!(taken.violation, EngineAccessViolation::DeadEntity);
    assert_eq!(taken.entity_bits, 0x2_0000_0007);
    assert_eq!(taken.script_type_id, 0xdead_beef);
    assert!(taken.message.contains("dead node storage"));

    // The slot is emptied by the take.
    assert!(!is_pending());
    assert!(take().is_none());
}

#[test]
fn first_report_wins() {
    clear();
    report(sample(EngineAccessViolation::DeadEntity));
    // A second, different violation in the same window must not overwrite
    // the root cause.
    report(sample(EngineAccessViolation::OffThread));

    let taken = take().expect("a fatal was reported");
    assert_eq!(taken.violation, EngineAccessViolation::DeadEntity);
    clear();
}

#[test]
fn bail_if_fatal_is_noop_when_clear() {
    clear();
    // Must not panic when nothing is pending.
    bail_if_fatal();
    assert!(!is_pending());
}

#[test]
fn bail_if_fatal_panics_and_clears_when_pending() {
    clear();
    report(sample(EngineAccessViolation::NoActiveWorld));

    let result = std::panic::catch_unwind(bail_if_fatal);
    assert!(result.is_err(), "a pending fatal must panic");

    // The panic path took the record, so the slot is clean for the next
    // window on this thread.
    assert!(!is_pending());
}

#[test]
fn unknown_raw_code_is_retained() {
    assert_eq!(
        EngineAccessViolation::from_raw(4),
        EngineAccessViolation::Unknown
    );
    assert_eq!(
        EngineAccessViolation::from_raw(0),
        EngineAccessViolation::DeadEntity
    );
}
