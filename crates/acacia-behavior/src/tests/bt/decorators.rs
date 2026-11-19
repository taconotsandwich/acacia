use crate::{AbortPolicy, LayerStatus};

use super::{
    abort, complete_requests, condition, cooldown, guard, invert, repeat, selector, sequence, task,
    tick, timeout,
};
use crate::bt::{BtRegionRuntime, BtRequest, BtResponse};

#[test]
fn invert_swaps_terminals_and_preserves_running() {
    for (child_status, expected) in [
        (LayerStatus::Success, LayerStatus::Failure),
        (LayerStatus::Failure, LayerStatus::Success),
        (LayerStatus::Running, LayerStatus::Running),
    ] {
        let mut runtime = BtRegionRuntime::new(&invert(task(0)));
        let (status, _) = tick(&mut runtime, 0.1, |request| match request {
            BtRequest::Task { .. } => BtResponse::Task(child_status),
            _ => panic!("unexpected request: {request:?}"),
        });
        assert_eq!(status, expected);
    }
}

#[test]
fn repeat_ticks_once_counts_both_terminals_and_never_propagates_failure() {
    let mut runtime = BtRegionRuntime::new(&repeat(3, task(0)));
    let child_results = [
        LayerStatus::Failure,
        LayerStatus::Success,
        LayerStatus::Failure,
    ];
    let expected = [
        LayerStatus::Running,
        LayerStatus::Running,
        LayerStatus::Success,
    ];

    for (child_result, expected_status) in child_results.into_iter().zip(expected) {
        let mut task_requests = 0;
        let (status, requests) = tick(&mut runtime, 0.25, |request| match request {
            BtRequest::Task { just_entered, .. } => {
                task_requests += 1;
                assert!(just_entered);
                BtResponse::Task(child_result)
            }
            _ => panic!("unexpected request: {request:?}"),
        });
        assert_eq!(status, expected_status);
        assert_eq!(task_requests, 1);
        assert_eq!(complete_requests(&requests).len(), 1);
    }

    let (status, _) = tick(&mut runtime, 0.25, |request| match request {
        BtRequest::Task { just_entered, .. } => {
            assert!(just_entered);
            BtResponse::Task(LayerStatus::Failure)
        }
        _ => panic!("unexpected request: {request:?}"),
    });
    assert_eq!(status, LayerStatus::Running);

    let mut forever = BtRegionRuntime::new(&repeat(-1, condition(0)));
    for _ in 0..4 {
        let (status, _) = tick(&mut forever, 0.1, |request| match request {
            BtRequest::Condition { .. } => BtResponse::Condition(false),
            _ => panic!("unexpected request: {request:?}"),
        });
        assert_eq!(status, LayerStatus::Running);
    }
}

#[test]
fn repeat_does_not_reset_a_preserved_running_child_between_iterations() {
    let root = repeat(-1, guard(0, AbortPolicy::None, task(1)));
    let mut runtime = BtRegionRuntime::new(&root);

    let (status, _) = tick(&mut runtime, 0.1, |request| match request {
        BtRequest::Condition { .. } => BtResponse::Condition(true),
        BtRequest::Task { just_entered, .. } => {
            assert!(just_entered);
            BtResponse::Task(LayerStatus::Running)
        }
        _ => panic!("unexpected request: {request:?}"),
    });
    assert_eq!(status, LayerStatus::Running);

    let (status, requests) = tick(&mut runtime, 0.1, |request| match request {
        BtRequest::Condition { .. } => BtResponse::Condition(false),
        _ => panic!("unexpected request: {request:?}"),
    });
    assert_eq!(status, LayerStatus::Running);
    assert_eq!(complete_requests(&requests).len(), 1);

    let (status, _) = tick(&mut runtime, 0.1, |request| match request {
        BtRequest::Condition { .. } => BtResponse::Condition(true),
        BtRequest::Task { just_entered, .. } => {
            assert!(!just_entered);
            BtResponse::Task(LayerStatus::Running)
        }
        _ => panic!("unexpected request: {request:?}"),
    });
    assert_eq!(status, LayerStatus::Running);
}

#[test]
fn cooldown_excludes_completion_delta_allows_equality_and_abort_clears_it() {
    let mut runtime = BtRegionRuntime::new(&cooldown(0.5, task(0)));
    let mut calls = 0;

    let (status, _) = tick(&mut runtime, 0.4, |request| match request {
        BtRequest::Task { .. } => {
            calls += 1;
            BtResponse::Task(LayerStatus::Success)
        }
        _ => panic!("unexpected request: {request:?}"),
    });
    assert_eq!(status, LayerStatus::Success);

    let (status, requests) = tick(&mut runtime, 0.25, |request| {
        panic!("cooldown should not request its child: {request:?}")
    });
    assert_eq!(status, LayerStatus::Failure);
    assert!(complete_requests(&requests).is_empty());

    let (status, _) = tick(&mut runtime, 0.25, |request| match request {
        BtRequest::Task { .. } => {
            calls += 1;
            BtResponse::Task(LayerStatus::Success)
        }
        _ => panic!("unexpected request: {request:?}"),
    });
    assert_eq!(status, LayerStatus::Success);
    assert_eq!(calls, 2);

    abort(&mut runtime, |request| {
        panic!("unexpected request: {request:?}")
    });
    let (status, _) = tick(&mut runtime, 0.0, |request| match request {
        BtRequest::Task { .. } => {
            calls += 1;
            BtResponse::Task(LayerStatus::Success)
        }
        _ => panic!("unexpected request: {request:?}"),
    });
    assert_eq!(status, LayerStatus::Success);
    assert_eq!(calls, 3);
}

#[test]
fn timeout_ticks_at_equality_and_aborts_before_child_after_boundary() {
    let mut runtime = BtRegionRuntime::new(&timeout(0.3, task(0)));
    let mut task_calls = 0;
    let (status, _) = tick(&mut runtime, 0.3, |request| match request {
        BtRequest::Task { .. } => {
            task_calls += 1;
            BtResponse::Task(LayerStatus::Running)
        }
        _ => panic!("unexpected request: {request:?}"),
    });
    assert_eq!(status, LayerStatus::Running);

    let (status, requests) = tick(&mut runtime, 0.01, |request| match request {
        BtRequest::LeafAbort { .. } => BtResponse::LeafAbortDelivered,
        _ => panic!("unexpected request: {request:?}"),
    });
    assert_eq!(status, LayerStatus::Failure);
    assert_eq!(task_calls, 1);
    assert!(matches!(requests[0], BtRequest::LeafAbort { .. }));
}

#[test]
fn every_guard_abort_policy_preserves_or_aborts_the_running_child() {
    for policy in [
        AbortPolicy::None,
        AbortPolicy::SelfOnly,
        AbortPolicy::LowerPriority,
        AbortPolicy::Both,
    ] {
        let mut runtime = BtRegionRuntime::new(&guard(0, policy, task(1)));
        let mut task_entries = Vec::new();

        let (status, _) = tick(&mut runtime, 0.1, |request| match request {
            BtRequest::Condition { .. } => BtResponse::Condition(true),
            BtRequest::Task { just_entered, .. } => {
                task_entries.push(just_entered);
                BtResponse::Task(LayerStatus::Running)
            }
            _ => panic!("unexpected request: {request:?}"),
        });
        assert_eq!(status, LayerStatus::Running);

        let (status, requests) = tick(&mut runtime, 0.1, |request| match request {
            BtRequest::Condition { .. } => BtResponse::Condition(false),
            BtRequest::LeafAbort { .. } => BtResponse::LeafAbortDelivered,
            _ => panic!("unexpected request: {request:?}"),
        });
        assert_eq!(status, LayerStatus::Failure);
        let should_abort = matches!(policy, AbortPolicy::SelfOnly | AbortPolicy::Both);
        assert_eq!(
            complete_requests(&requests)
                .iter()
                .any(|request| matches!(request, BtRequest::LeafAbort { .. })),
            should_abort
        );

        let (status, _) = tick(&mut runtime, 0.1, |request| match request {
            BtRequest::Condition { .. } => BtResponse::Condition(true),
            BtRequest::Task { just_entered, .. } => {
                task_entries.push(just_entered);
                BtResponse::Task(LayerStatus::Running)
            }
            _ => panic!("unexpected request: {request:?}"),
        });
        assert_eq!(status, LayerStatus::Running);
        assert_eq!(task_entries, vec![true, should_abort]);
    }
}

#[test]
fn selector_preemption_scans_left_to_right_then_rechecks_the_winner() {
    let root = selector(vec![
        guard(0, AbortPolicy::LowerPriority, task(1)),
        guard(2, AbortPolicy::LowerPriority, task(3)),
        task(4),
    ]);
    let mut runtime = BtRegionRuntime::new(&root);

    let (status, _) = tick(&mut runtime, 0.1, |request| match request {
        BtRequest::Condition { .. } => BtResponse::Condition(false),
        BtRequest::Task { leaf, .. } if leaf.index() == 4 => BtResponse::Task(LayerStatus::Running),
        _ => panic!("unexpected request: {request:?}"),
    });
    assert_eq!(status, LayerStatus::Running);

    let mut order = Vec::new();
    let (status, _) = tick(&mut runtime, 0.1, |request| match request {
        BtRequest::Condition { leaf, .. } => {
            order.push(format!("condition:{}", leaf.index()));
            BtResponse::Condition(leaf.index() == 2)
        }
        BtRequest::LeafAbort { leaf, .. } => {
            order.push(format!("abort:{}", leaf.index()));
            BtResponse::LeafAbortDelivered
        }
        BtRequest::Task { leaf, .. } => {
            order.push(format!("task:{}", leaf.index()));
            BtResponse::Task(LayerStatus::Success)
        }
        _ => panic!("unexpected request: {request:?}"),
    });
    assert_eq!(status, LayerStatus::Success);
    assert_eq!(
        order,
        vec![
            "condition:0",
            "condition:2",
            "abort:4",
            "condition:2",
            "task:3",
        ]
    );
}

#[test]
fn lower_priority_traversal_is_child_order_and_stops_at_first_match() {
    let high = sequence(vec![
        guard(0, AbortPolicy::LowerPriority, task(1)),
        guard(2, AbortPolicy::LowerPriority, task(3)),
    ]);
    let mut runtime = BtRegionRuntime::new(&selector(vec![high, task(4)]));

    tick(&mut runtime, 0.1, |request| match request {
        BtRequest::Condition { .. } => BtResponse::Condition(false),
        BtRequest::Task { leaf, .. } if leaf.index() == 4 => BtResponse::Task(LayerStatus::Running),
        _ => panic!("unexpected request: {request:?}"),
    });

    let mut order = Vec::new();
    let (status, _) = tick(&mut runtime, 0.1, |request| match request {
        BtRequest::Condition { leaf, .. } => {
            order.push(format!("condition:{}", leaf.index()));
            BtResponse::Condition(true)
        }
        BtRequest::LeafAbort { leaf, .. } => {
            order.push(format!("abort:{}", leaf.index()));
            BtResponse::LeafAbortDelivered
        }
        BtRequest::Task { leaf, .. } => {
            order.push(format!("task:{}", leaf.index()));
            BtResponse::Task(LayerStatus::Success)
        }
        _ => panic!("unexpected request: {request:?}"),
    });
    assert_eq!(status, LayerStatus::Success);
    assert_eq!(
        order,
        vec![
            "condition:0",
            "abort:4",
            "condition:0",
            "task:1",
            "condition:2",
            "task:3",
        ]
    );
}

#[test]
fn guard_hides_nested_lower_priority_guards() {
    let nested = guard(
        0,
        AbortPolicy::None,
        guard(1, AbortPolicy::LowerPriority, task(2)),
    );
    let mut runtime = BtRegionRuntime::new(&selector(vec![nested, task(3)]));

    tick(&mut runtime, 0.1, |request| match request {
        BtRequest::Condition { leaf, .. } if leaf.index() == 0 => BtResponse::Condition(false),
        BtRequest::Task { leaf, .. } if leaf.index() == 3 => BtResponse::Task(LayerStatus::Running),
        _ => panic!("unexpected request: {request:?}"),
    });

    let mut requests_seen = Vec::new();
    let (status, _) = tick(&mut runtime, 0.1, |request| match request {
        BtRequest::Task {
            leaf, just_entered, ..
        } if leaf.index() == 3 => {
            requests_seen.push("low-task");
            assert!(!just_entered);
            BtResponse::Task(LayerStatus::Running)
        }
        _ => panic!("nested guard should be hidden, got {request:?}"),
    });
    assert_eq!(status, LayerStatus::Running);
    assert_eq!(requests_seen, vec!["low-task"]);
}
