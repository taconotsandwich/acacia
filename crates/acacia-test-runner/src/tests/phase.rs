use super::*;

#[test]
fn a_worker_that_does_not_answer_is_out_of_time_only_after_the_limit_and_the_grace() {
    let running = AtomicBool::new(false);
    let mut phase = Phase::begin("starting the test worker", Duration::ZERO);
    phase.continue_as("loading the project");
    let failure = phase.failure("no answer", &running);
    assert_eq!(failure.kind, FailureKind::Timeout);
    assert_eq!(failure.message, "loading the project took longer than 0ns: no answer");

    let phase = phase.with_grace(Duration::from_secs(60));
    assert!(phase.deadline() > Instant::now() + Duration::from_secs(30));
    let failure = phase.failure("the process exited", &running);
    assert_eq!(failure.kind, FailureKind::Infrastructure);
    assert_eq!(failure.message, "loading the project failed: the process exited");
}

#[test]
fn a_canceled_phase_is_canceled_even_when_its_time_is_up() {
    let phase = Phase::begin("running the test", Duration::ZERO);
    let failure = phase.failure("the process was canceled", &AtomicBool::new(true));
    assert_eq!(failure.kind, FailureKind::Canceled);
    assert_eq!(failure.message, "the process was canceled");
}
