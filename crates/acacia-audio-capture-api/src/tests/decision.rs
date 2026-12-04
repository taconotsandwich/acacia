use super::*;

fn fields(decision: RecordedDecision) -> (u64, Option<u64>, bool) {
    (decision.queries, decision.first_true, decision.reversed)
}

#[test]
fn capture_counts_queries_only_once_enabled() {
    let trace = DecisionTrace::default();
    assert!(!trace.query(|| false));
    assert!(trace.query(|| true));
    assert_eq!(fields(trace.recorded()), (0, None, false));
    assert_eq!(trace.capture_cursor(), 0);
    assert!(!trace.query(|| false));
    assert!(!trace.query(|| false));
    assert_eq!(fields(trace.recorded()), (2, None, false));
    let cursor = trace.capture_cursor();
    assert_eq!(cursor, 2);
    assert!(trace.query(|| true));
    assert!(trace.query(|| true));
    assert_eq!(fields(trace.recorded()), (4, Some(2), false));
    assert_eq!(fields(trace.recorded_since(cursor)), (2, Some(0), false));
    assert_eq!(fields(trace.recorded_since(4)), (0, None, false));
}

#[test]
fn enable_starts_counting_without_a_cursor() {
    let trace = DecisionTrace::default();
    trace.enable();
    assert!(trace.query(|| true));
    assert_eq!(fields(trace.recorded()), (1, Some(0), false));
}

#[test]
fn a_false_answer_after_a_true_one_is_recorded_as_reversed() {
    let trace = DecisionTrace::default();
    trace.enable();
    assert!(!trace.query(|| false));
    assert!(trace.query(|| true));
    assert!(!trace.query(|| false));
    let recorded = trace.recorded();
    assert_eq!(fields(recorded), (3, Some(1), true));
    assert!(recorded.validate().is_err());
}

#[test]
fn a_cursor_past_the_recorded_queries_is_reversed() {
    let trace = DecisionTrace::default();
    trace.enable();
    assert!(!trace.query(|| false));
    assert_eq!(fields(trace.recorded_since(2)), (0, None, true));
}

#[test]
fn recorded_decisions_validate_their_first_true_query() {
    let decision = |queries, first_true, reversed| RecordedDecision {
        queries,
        first_true,
        reversed,
    };
    assert!(decision(0, None, false).validate().is_ok());
    assert!(decision(3, Some(2), false).validate().is_ok());
    assert!(decision(3, Some(3), false).validate().is_err());
    assert!(decision(3, None, true).validate().is_err());
}

#[test]
fn replay_answers_from_the_record_and_fails_past_it() {
    let memory = acacia_audio_core::AudioMemory::default();
    let failure = ReplayFailure::new(&memory).unwrap();
    let decision = RecordedDecision {
        queries: 3,
        first_true: Some(1),
        reversed: false,
    };
    let trace = DecisionTrace::replay(decision, Arc::clone(&failure)).unwrap();
    let live = || panic!("replay never reads the live value");
    assert!(!trace.query(live));
    assert!(trace.query(live));
    assert!(trace.query(live));
    assert!(!failure.failed());
    assert!(!trace.query(live));
    assert!(failure.failed());
}
