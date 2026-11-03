use crate::{
    BehaviorClock, BehaviorGraph, BehaviorOutcome, ExecutionId, ExitCause, FEEDBACK_CAPACITY,
    FeedbackRejected, LayerStatus, LeafResult, PausePolicy, VmFeedback, VmYield,
};

use super::driver::{Driver, delayed_graph, sequence_graph};

fn outcome(value: u64) -> BehaviorOutcome {
    BehaviorOutcome { kind: 7, value }
}

/// A sequence whose first task is running, with an empty trace.
fn running() -> (Driver, ExecutionId) {
    let mut driver = Driver::new(sequence_graph());
    driver.tick();
    driver.take_trace();
    let first = driver.execution_of("First");
    (driver, first)
}

#[test]
fn outcomes_arrive_in_order_before_the_next_evaluation() {
    let (mut driver, first) = running();
    driver
        .vm
        .post_feedback(first, outcome(1))
        .expect("first queued");
    driver
        .vm
        .post_feedback(first, outcome(2))
        .expect("second queued");
    assert!(driver.trace.is_empty(), "posting must not run the graph");

    driver.tick();
    assert_eq!(
        driver.take_trace(),
        ["feedback:1", "feedback:2", "task:First"]
    );

    driver.tick();
    assert_eq!(driver.take_trace(), ["task:First"], "delivered only once");
}

#[test]
fn a_delivered_outcome_carries_the_identity_it_was_posted_for() {
    let (mut driver, first) = running();
    driver.vm.post_feedback(first, outcome(1)).expect("queued");

    assert_eq!(
        driver.vm.begin_tick(0.25),
        Ok(VmYield::Feedback(VmFeedback {
            execution: first,
            outcome: outcome(1)
        }))
    );
    assert_eq!(driver.vm.evaluation_delta(), 0.25);
    driver.vm.cancel_operation().expect("cancel");
}

#[test]
fn posting_while_a_leaf_is_suspended_waits_for_a_later_evaluation() {
    let (mut driver, first) = running();
    let request = driver.vm.begin_tick(0.25).expect("tick");
    assert!(matches!(request, VmYield::Leaf(_)));

    driver.vm.post_feedback(first, outcome(1)).expect("queued");

    assert_eq!(
        driver.vm.submit(LeafResult::Task(LayerStatus::Running)),
        Ok(VmYield::Complete(LayerStatus::Running)),
        "the running evaluation must not see the outcome"
    );
    driver.tick();
    assert_eq!(driver.take_trace(), ["feedback:1", "task:First"]);
}

#[test]
fn posting_during_delivery_waits_for_the_next_evaluation() {
    let (mut driver, first) = running();
    driver.vm.post_feedback(first, outcome(1)).expect("queued");
    let delivered = driver.vm.begin_tick(0.25).expect("delivery");
    assert!(matches!(delivered, VmYield::Feedback(_)));

    driver.vm.post_feedback(first, outcome(2)).expect("queued");

    let next = driver.vm.continue_event().expect("delivered");
    driver.pump(next);
    assert_eq!(driver.take_trace(), ["task:First"]);
    driver.tick();
    assert_eq!(driver.take_trace(), ["feedback:2", "task:First"]);
}

#[test]
fn outcomes_for_ended_or_unknown_activations_are_refused() {
    let (mut driver, first) = running();
    let stale = Err(FeedbackRejected::Stale);
    assert_eq!(
        driver
            .vm
            .post_feedback(ExecutionId::from_bits(9999), outcome(1)),
        stale,
        "never issued"
    );

    driver.succeeding_tasks = vec!["First"];
    driver.tick();
    assert_eq!(
        driver.vm.post_feedback(first, outcome(1)),
        stale,
        "completed"
    );
    let second = driver.execution_of("Second");
    assert_eq!(driver.vm.post_feedback(second, outcome(1)), Ok(()));

    driver.reset();
    assert_eq!(
        driver.vm.post_feedback(second, outcome(1)),
        stale,
        "restarted"
    );

    driver.succeeding_tasks.clear();
    driver.tick();
    let restarted = driver.execution_of("First");
    assert_ne!(restarted, first);
    let replacement = BehaviorGraph::from_runtime_bytes(&sequence_graph()).expect("replacement");
    let swap = driver.vm.begin_swap(replacement, false).expect("swap");
    driver.pump(swap);
    assert_eq!(
        driver.vm.post_feedback(restarted, outcome(1)),
        stale,
        "replaced"
    );

    driver.tick();
    let replaced = driver.execution_of("First");
    driver.stop(ExitCause::Cancelled);
    assert_eq!(
        driver.vm.post_feedback(replaced, outcome(1)),
        stale,
        "stopped"
    );
}

#[test]
fn an_outcome_is_dropped_when_its_activation_ends_before_delivery() {
    let (mut driver, first) = running();
    driver.vm.post_feedback(first, outcome(1)).expect("queued");

    driver.reset();
    driver.tick();

    assert_eq!(driver.take_trace(), ["exited:First:Reset", "task:First"]);
    assert_eq!(driver.vm.dropped_feedback(), 1);
}

#[test]
fn the_queue_refuses_outcomes_past_its_capacity_until_it_drains() {
    let (mut driver, first) = running();
    for value in 0..FEEDBACK_CAPACITY as u64 {
        driver
            .vm
            .post_feedback(first, outcome(value))
            .expect("within capacity");
    }
    assert_eq!(
        driver.vm.post_feedback(first, outcome(99)),
        Err(FeedbackRejected::Full)
    );

    driver.tick();
    let trace = driver.take_trace();
    assert_eq!(trace.len(), FEEDBACK_CAPACITY + 1);
    assert_eq!(trace[FEEDBACK_CAPACITY - 1], "feedback:63");
    assert_eq!(driver.vm.post_feedback(first, outcome(99)), Ok(()));
}

#[test]
fn a_paused_execution_holds_its_outcomes_until_it_resumes() {
    let (mut driver, first) = running();
    driver.vm.pause().expect("pause");
    driver.vm.post_feedback(first, outcome(1)).expect("queued");

    driver.tick();
    assert!(driver.trace.is_empty());

    driver.vm.resume().expect("resume");
    driver.tick();
    assert_eq!(driver.take_trace(), ["feedback:1", "task:First"]);
}

#[test]
fn a_lower_tick_rate_delivers_only_when_it_evaluates() {
    let mut driver = Driver::new(sequence_graph());
    driver
        .vm
        .configure_clock(BehaviorClock::Frame, 2, 0, PausePolicy::Freeze)
        .expect("valid clock");
    driver.step(BehaviorClock::Frame, 0, 0.25);
    driver.take_trace();
    let first = driver.execution_of("First");
    driver.vm.post_feedback(first, outcome(1)).expect("queued");

    driver.step(BehaviorClock::Frame, 1, 0.25);
    assert!(driver.trace.is_empty());

    driver.step(BehaviorClock::Frame, 2, 0.25);
    assert_eq!(driver.take_trace(), ["feedback:1", "task:First"]);
}

#[test]
fn abandoning_delivery_keeps_the_rest_and_the_time_it_was_going_to_cover() {
    let (mut driver, first) = running();
    driver.vm.post_feedback(first, outcome(1)).expect("queued");
    driver.vm.post_feedback(first, outcome(2)).expect("queued");
    let delivered = driver.vm.begin_tick(0.25).expect("delivery");
    assert!(matches!(delivered, VmYield::Feedback(_)));

    driver.vm.cancel_operation().expect("cancel");
    assert_eq!(driver.vm.evaluation_delta(), 0.0);

    let next = driver.vm.begin_tick(0.5).expect("next evaluation");
    assert!(
        matches!(next, VmYield::Feedback(feedback) if feedback.outcome == outcome(2)),
        "the undelivered outcome must still come first"
    );
    assert_eq!(driver.vm.evaluation_delta(), 0.75);
    driver.pump(next);
    assert_eq!(driver.task_deltas.last(), Some(&0.75));
    assert_eq!(driver.vm.evaluation_delta(), 0.0);
}

#[test]
fn releasing_the_owner_during_delivery_still_ends_every_activation_once() {
    let (mut driver, first) = running();
    driver.vm.post_feedback(first, outcome(1)).expect("queued");
    driver.vm.post_feedback(first, outcome(2)).expect("queued");
    let delivered = driver.vm.begin_tick(0.25).expect("delivery");
    assert!(matches!(delivered, VmYield::Feedback(_)));

    let exits = driver.vm.release_owner();

    assert_eq!(exits.len(), 1);
    assert_eq!(exits[0].execution, first);
    assert_eq!(exits[0].cause, ExitCause::OwnerLost);
    assert_eq!(
        driver.vm.post_feedback(first, outcome(3)),
        Err(FeedbackRejected::Stale)
    );
}

#[test]
fn a_state_activation_accepts_outcomes_until_it_ends() {
    let mut driver = Driver::new(delayed_graph());
    driver.tick();
    driver.take_trace();
    let wait = driver.states[0];
    driver.vm.post_feedback(wait, outcome(1)).expect("queued");

    driver.tick();
    assert_eq!(driver.take_trace(), ["feedback:1"]);
    driver.tick();
    driver.tick();
    driver.tick();
    assert_eq!(driver.take_trace(), ["state:1"]);

    assert_eq!(
        driver.vm.post_feedback(wait, outcome(2)),
        Err(FeedbackRejected::Stale)
    );
    let next = *driver.states.last().expect("entered the next state");
    assert_ne!(next, wait);
    assert_eq!(driver.vm.post_feedback(next, outcome(2)), Ok(()));
}
