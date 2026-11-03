use super::harness::{Harness, StateSpec, Trace, TransitionSpec};
use crate::LayerStatus;

#[test]
fn tick_orders_body_actions_transitions_and_events() {
    let states = [
        StateSpec::new("A")
            .enter(&["enter-a-1", "enter-a-2"])
            .update(&["update-a"])
            .exit(&["exit-a-1", "exit-a-2"])
            .body("BodyA"),
        StateSpec::new("B")
            .enter(&["enter-b-1", "enter-b-2"])
            .body("BodyB")
            .terminal(LayerStatus::Success),
    ];
    let transitions = [TransitionSpec::new("A", "B").priority(7).condition("go")];
    let mut harness = Harness::new("A", &states, &transitions);

    assert_eq!(
        harness.tick(99.0),
        super::super::FsmCompletion::Tick(LayerStatus::Running)
    );
    assert_eq!(harness.current_state(), Some("A"));
    assert_eq!(harness.previous_state(), None);
    assert_eq!(
        harness.take_trace(),
        vec![
            Trace::CreateBody("BodyA".into()),
            Trace::Action("enter-a-1".into()),
            Trace::Action("enter-a-2".into()),
            Trace::StateChange {
                from: None,
                to: "A".into(),
                priority: 0,
                forced: false,
            },
            Trace::Complete(super::super::FsmCompletion::Tick(LayerStatus::Running)),
        ]
    );

    harness.set_condition("go", true);
    harness.push_body_status(LayerStatus::Failure);
    assert_eq!(
        harness.tick(0.25),
        super::super::FsmCompletion::Tick(LayerStatus::Success)
    );
    assert_eq!(harness.current_state(), Some("B"));
    assert_eq!(harness.previous_state(), Some("A"));
    assert_eq!(harness.reported_status(), LayerStatus::Success);
    assert_eq!(
        harness.take_trace(),
        vec![
            Trace::TickBody("BodyA".into(), 0.25),
            Trace::Condition("go".into()),
            Trace::AbortBody("BodyA".into()),
            Trace::Action("exit-a-1".into()),
            Trace::Action("exit-a-2".into()),
            Trace::CreateBody("BodyB".into()),
            Trace::Action("enter-b-1".into()),
            Trace::Action("enter-b-2".into()),
            Trace::StateChange {
                from: Some("A".into()),
                to: "B".into(),
                priority: 7,
                forced: false,
            },
            Trace::Complete(super::super::FsmCompletion::Tick(LayerStatus::Success)),
        ]
    );
}

#[test]
fn delay_cancellation_wait_and_guard_maturation_preserve_all_timers() {
    let states = [
        StateSpec::new("A").update(&["stay"]),
        StateSpec::new("B"),
        StateSpec::new("C"),
    ];
    let transitions = [
        TransitionSpec::new("B", "C")
            .delay(10.0)
            .condition("inactive"),
        TransitionSpec::new("A", "B")
            .delay(0.25)
            .condition("ready")
            .guard("allowed"),
    ];
    let mut harness = Harness::new("A", &states, &transitions);
    harness.tick(0.0);
    harness.take_trace();
    harness.set_condition("ready", true);

    harness.tick(0.125);
    assert_eq!(
        harness.take_trace(),
        vec![
            Trace::Condition("ready".into()),
            Trace::Action("stay".into()),
            Trace::Complete(super::super::FsmCompletion::Tick(LayerStatus::Running)),
        ]
    );
    let timers = harness.timer_snapshots();
    assert_eq!(
        timers
            .iter()
            .map(|timer| timer.declaration_index)
            .collect::<Vec<_>>(),
        vec![0, 1]
    );
    assert_eq!(timers[0].elapsed, 0.125);
    assert_eq!(timers[0].delay, 10.0);
    assert_eq!(timers[1].elapsed, 0.125);
    assert_eq!(timers[1].delay, 0.25);

    harness.set_condition("ready", false);
    harness.tick(0.125);
    assert_eq!(
        harness
            .timer_snapshots()
            .iter()
            .map(|timer| (timer.declaration_index, timer.elapsed))
            .collect::<Vec<_>>(),
        vec![(0, 0.25)]
    );
    harness.take_trace();

    harness.set_condition("ready", true);
    harness.tick(0.125);
    assert!(
        !harness
            .take_trace()
            .contains(&Trace::Condition("allowed".into()))
    );

    harness.tick(0.125);
    assert_eq!(
        harness.take_trace(),
        vec![
            Trace::Condition("ready".into()),
            Trace::Condition("allowed".into()),
            Trace::Action("stay".into()),
            Trace::Complete(super::super::FsmCompletion::Tick(LayerStatus::Running)),
        ]
    );
    assert_eq!(
        harness
            .timer_snapshots()
            .iter()
            .map(|timer| (timer.declaration_index, timer.elapsed))
            .collect::<Vec<_>>(),
        vec![(0, 0.5)]
    );

    harness.set_condition("allowed", true);
    harness.tick(0.25);
    assert_eq!(harness.current_state(), Some("B"));
    assert_eq!(harness.timer_snapshots(), Vec::new());
    assert_eq!(
        harness.take_trace(),
        vec![
            Trace::Condition("ready".into()),
            Trace::Condition("allowed".into()),
            Trace::StateChange {
                from: Some("A".into()),
                to: "B".into(),
                priority: 0,
                forced: false,
            },
            Trace::Complete(super::super::FsmCompletion::Tick(LayerStatus::Running)),
        ]
    );
}

#[test]
fn state_priority_and_declaration_ties_precede_wildcards() {
    let states = [
        StateSpec::new("A"),
        StateSpec::new("B"),
        StateSpec::new("C"),
        StateSpec::new("D"),
    ];
    let transitions = [
        TransitionSpec::new("A", "B")
            .priority(100)
            .condition("first-tie"),
        TransitionSpec::new("A", "C")
            .priority(100)
            .condition("second-tie"),
        TransitionSpec::new("A", "D")
            .priority(-1)
            .condition("lower-priority"),
        TransitionSpec::new("*", "D")
            .priority(-100)
            .condition("wildcard"),
    ];
    let mut harness = Harness::new("A", &states, &transitions);
    harness.tick(0.0);
    harness.take_trace();
    harness.set_condition("first-tie", true);
    harness.set_condition("second-tie", true);
    harness.set_condition("lower-priority", false);
    harness.set_condition("wildcard", true);

    harness.tick(0.1);
    assert_eq!(harness.current_state(), Some("B"));
    assert_eq!(
        harness.take_trace(),
        vec![
            Trace::Condition("lower-priority".into()),
            Trace::Condition("first-tie".into()),
            Trace::StateChange {
                from: Some("A".into()),
                to: "B".into(),
                priority: 100,
                forced: false,
            },
            Trace::Complete(super::super::FsmCompletion::Tick(LayerStatus::Running)),
        ]
    );

    harness.force("A");
    harness.take_trace();
    harness.set_condition("first-tie", false);
    harness.tick(0.1);
    assert_eq!(harness.current_state(), Some("C"));
    assert_eq!(
        harness.take_trace(),
        vec![
            Trace::Condition("lower-priority".into()),
            Trace::Condition("first-tie".into()),
            Trace::Condition("second-tie".into()),
            Trace::StateChange {
                from: Some("A".into()),
                to: "C".into(),
                priority: 100,
                forced: false,
            },
            Trace::Complete(super::super::FsmCompletion::Tick(LayerStatus::Running)),
        ]
    );
}

#[test]
fn wildcard_self_skips_side_effects_and_explicit_self_reenters() {
    let states = [StateSpec::new("A"), StateSpec::new("B")];
    let transitions = [
        TransitionSpec::new("*", "A")
            .priority(-10)
            .condition("self"),
        TransitionSpec::new("*", "B")
            .condition("other")
            .guard("zero-delay-guard"),
    ];
    let mut wildcard = Harness::new("A", &states, &transitions);
    wildcard.tick(0.0);
    wildcard.take_trace();
    wildcard.set_condition("self", true);
    wildcard.set_condition("other", true);
    wildcard.set_condition("zero-delay-guard", false);

    wildcard.tick(0.1);
    assert_eq!(wildcard.current_state(), Some("B"));
    assert_eq!(
        wildcard.take_trace(),
        vec![
            Trace::Condition("other".into()),
            Trace::StateChange {
                from: Some("A".into()),
                to: "B".into(),
                priority: 0,
                forced: false,
            },
            Trace::Complete(super::super::FsmCompletion::Tick(LayerStatus::Running)),
        ]
    );

    let states = [StateSpec::new("A")
        .enter(&["enter"])
        .exit(&["exit"])
        .body("Body")];
    let transitions = [TransitionSpec::new("A", "A").condition("again")];
    let mut explicit = Harness::new("A", &states, &transitions);
    explicit.tick(0.0);
    explicit.take_trace();
    explicit.set_condition("again", true);
    explicit.tick(0.1);
    assert_eq!(explicit.previous_state(), Some("A"));
    assert_eq!(
        explicit.take_trace(),
        vec![
            Trace::TickBody("Body".into(), 0.1),
            Trace::Condition("again".into()),
            Trace::AbortBody("Body".into()),
            Trace::Action("exit".into()),
            Trace::CreateBody("Body".into()),
            Trace::Action("enter".into()),
            Trace::StateChange {
                from: Some("A".into()),
                to: "A".into(),
                priority: 0,
                forced: false,
            },
            Trace::Complete(super::super::FsmCompletion::Tick(LayerStatus::Running)),
        ]
    );
}

#[test]
fn body_status_is_fresh_requires_a_body_and_does_not_drive_parent_status() {
    let states = [
        StateSpec::new("A").update(&["update"]).body("Body"),
        StateSpec::new("B"),
    ];
    let transitions = [TransitionSpec::new("A", "B").on_status(LayerStatus::Success)];
    let mut fresh = Harness::new("A", &states, &transitions);
    fresh.tick(0.0);
    fresh.take_trace();
    fresh.push_body_status(LayerStatus::Failure);
    fresh.tick(0.1);
    assert_eq!(fresh.current_state(), Some("A"));
    assert_eq!(fresh.reported_status(), LayerStatus::Running);
    assert_eq!(
        fresh.take_trace(),
        vec![
            Trace::TickBody("Body".into(), 0.1),
            Trace::Action("update".into()),
            Trace::Complete(super::super::FsmCompletion::Tick(LayerStatus::Running)),
        ]
    );

    fresh.push_body_status(LayerStatus::Success);
    fresh.tick(0.1);
    assert_eq!(fresh.current_state(), Some("B"));
    assert!(
        fresh
            .take_trace()
            .starts_with(&[Trace::TickBody("Body".into(), 0.1)])
    );

    let running_transition = [TransitionSpec::new("A", "B").on_status(LayerStatus::Running)];
    let mut running = Harness::new("A", &states, &running_transition);
    running.tick(0.0);
    running.take_trace();
    running.tick(0.1);
    assert_eq!(running.current_state(), Some("B"));

    let no_body_states = [StateSpec::new("A").update(&["update"]), StateSpec::new("B")];
    let mut absent = Harness::new("A", &no_body_states, &running_transition);
    absent.tick(0.0);
    absent.take_trace();
    absent.tick(0.1);
    assert_eq!(absent.current_state(), Some("A"));
    assert_eq!(
        absent.take_trace(),
        vec![
            Trace::Action("update".into()),
            Trace::Complete(super::super::FsmCompletion::Tick(LayerStatus::Running)),
        ]
    );

    let terminal_states = [StateSpec::new("A")
        .update(&["still-ticks"])
        .body("Body")
        .terminal(LayerStatus::Failure)];
    let mut terminal = Harness::new("A", &terminal_states, &[]);
    assert_eq!(
        terminal.tick(0.0),
        super::super::FsmCompletion::Tick(LayerStatus::Failure)
    );
    terminal.take_trace();
    terminal.tick(0.1);
    assert_eq!(
        terminal.take_trace(),
        vec![
            Trace::TickBody("Body".into(), 0.1),
            Trace::Action("still-ticks".into()),
            Trace::Complete(super::super::FsmCompletion::Tick(LayerStatus::Failure)),
        ]
    );
}

#[test]
fn force_before_tick_and_same_state_reentry_leave_cached_status_unchanged() {
    let states = [
        StateSpec::new("A")
            .enter(&["enter-a"])
            .exit(&["exit-a"])
            .body("BodyA")
            .terminal(LayerStatus::Success),
        StateSpec::new("B")
            .enter(&["enter-b"])
            .exit(&["exit-b"])
            .body("BodyB")
            .terminal(LayerStatus::Failure),
    ];
    let mut harness = Harness::new("A", &states, &[]);

    assert_eq!(harness.force("B"), super::super::FsmCompletion::ForceState);
    assert_eq!(harness.current_state(), Some("B"));
    assert_eq!(harness.previous_state(), None);
    assert_eq!(harness.reported_status(), LayerStatus::Running);
    assert_eq!(
        harness.take_trace(),
        vec![
            Trace::CreateBody("BodyB".into()),
            Trace::Action("enter-b".into()),
            Trace::StateChange {
                from: None,
                to: "B".into(),
                priority: 0,
                forced: true,
            },
            Trace::Complete(super::super::FsmCompletion::ForceState),
        ]
    );

    harness.tick(0.1);
    assert_eq!(harness.reported_status(), LayerStatus::Failure);
    harness.take_trace();
    harness.force("A");
    assert_eq!(harness.current_state(), Some("A"));
    assert_eq!(harness.previous_state(), Some("B"));
    assert_eq!(harness.reported_status(), LayerStatus::Failure);
    assert_eq!(
        harness.take_trace(),
        vec![
            Trace::AbortBody("BodyB".into()),
            Trace::Action("exit-b".into()),
            Trace::CreateBody("BodyA".into()),
            Trace::Action("enter-a".into()),
            Trace::StateChange {
                from: Some("B".into()),
                to: "A".into(),
                priority: 0,
                forced: true,
            },
            Trace::Complete(super::super::FsmCompletion::ForceState),
        ]
    );

    harness.force("A");
    assert_eq!(harness.previous_state(), Some("A"));
    assert_eq!(harness.reported_status(), LayerStatus::Failure);
    assert_eq!(
        harness.take_trace(),
        vec![
            Trace::AbortBody("BodyA".into()),
            Trace::Action("exit-a".into()),
            Trace::CreateBody("BodyA".into()),
            Trace::Action("enter-a".into()),
            Trace::StateChange {
                from: Some("A".into()),
                to: "A".into(),
                priority: 0,
                forced: true,
            },
            Trace::Complete(super::super::FsmCompletion::ForceState),
        ]
    );
}

#[test]
fn abort_and_reset_run_state_exit_once_after_the_body() {
    let states = [
        StateSpec::new("A")
            .enter(&["enter"])
            .update(&["update"])
            .exit(&["exit"])
            .body("Body")
            .terminal(LayerStatus::Success),
        StateSpec::new("B"),
    ];
    let transitions = [TransitionSpec::new("A", "B").delay(10.0)];
    let mut harness = Harness::new("A", &states, &transitions);
    harness.tick(0.0);
    harness.take_trace();
    harness.tick(0.5);
    assert_eq!(harness.reported_status(), LayerStatus::Success);
    assert_eq!(harness.timer_snapshots()[0].elapsed, 0.5);
    harness.take_trace();

    assert_eq!(harness.abort(), super::super::FsmCompletion::Abort);
    assert_eq!(harness.current_state(), Some("A"));
    assert_eq!(harness.previous_state(), None);
    assert_eq!(harness.active_body(), None);
    assert_eq!(harness.reported_status(), LayerStatus::Success);
    assert_eq!(harness.timer_snapshots()[0].elapsed, 0.5);
    assert_eq!(
        harness.take_trace(),
        vec![
            Trace::AbortBody("Body".into()),
            Trace::Action("exit".into()),
            Trace::Complete(super::super::FsmCompletion::Abort),
        ]
    );

    harness.abort();
    assert_eq!(
        harness.take_trace(),
        vec![Trace::Complete(super::super::FsmCompletion::Abort)]
    );

    harness.force("A");
    harness.take_trace();
    harness.tick(0.25);
    assert_eq!(harness.timer_snapshots()[0].elapsed, 0.25);
    harness.take_trace();
    assert_eq!(harness.reset(), super::super::FsmCompletion::Reset);
    assert_eq!(harness.current_state(), None);
    assert_eq!(harness.previous_state(), None);
    assert_eq!(harness.active_body(), None);
    assert_eq!(harness.reported_status(), LayerStatus::Running);
    assert_eq!(harness.timer_snapshots(), Vec::new());
    assert_eq!(
        harness.take_trace(),
        vec![
            Trace::AbortBody("Body".into()),
            Trace::Action("exit".into()),
            Trace::Complete(super::super::FsmCompletion::Reset),
        ]
    );
}

#[test]
fn cancelled_leaf_request_preserves_progress_and_allows_a_later_tick() {
    let states = [StateSpec::new("A"), StateSpec::new("B")];
    let transitions = [TransitionSpec::new("A", "B")
        .delay(1.0)
        .condition("managed-condition")];
    let mut harness = Harness::new("A", &states, &transitions);
    harness.tick(0.0);
    harness.take_trace();

    assert!(matches!(
        harness.begin_tick(0.25),
        super::super::FsmRequest::Condition(_)
    ));
    harness
        .cancel_operation()
        .expect("cancel pending condition");
    assert_eq!(harness.current_state(), Some("A"));
    assert_eq!(harness.timer_snapshots()[0].elapsed, 0.25);
    assert_eq!(
        harness.cancel_operation(),
        Err(super::super::FsmError::NoOperation)
    );

    harness.set_condition("managed-condition", false);
    assert_eq!(
        harness.tick(0.25),
        super::super::FsmCompletion::Tick(LayerStatus::Running)
    );
    assert_eq!(harness.current_state(), Some("A"));
    assert_eq!(harness.timer_snapshots(), Vec::new());
}
