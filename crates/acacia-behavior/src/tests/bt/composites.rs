use crate::{LayerStatus, LeafId, ParallelPolicy};

use super::{complete_requests, condition, parallel, selector, sequence, task, tick, wait};
use crate::bt::{BtRegionRuntime, BtRequest, BtResponse, BtRuntimeNodeId};

#[test]
fn sequence_and_selector_advance_immediate_children_with_full_delta_time() {
    let mut sequence_runtime = BtRegionRuntime::new(&sequence(vec![condition(0), wait(0.5)]));
    let (status, requests) = tick(&mut sequence_runtime, 0.5, |request| match request {
        BtRequest::Condition { .. } => BtResponse::Condition(true),
        _ => panic!("unexpected request: {request:?}"),
    });
    assert_eq!(status, LayerStatus::Success);
    assert_eq!(complete_requests(&requests).len(), 1);
    assert!(
        sequence_runtime
            .snapshot()
            .iter()
            .all(|node| node.status == LayerStatus::Success)
    );

    let mut selector_runtime = BtRegionRuntime::new(&selector(vec![condition(0), wait(0.5)]));
    let (status, requests) = tick(&mut selector_runtime, 0.5, |request| match request {
        BtRequest::Condition { .. } => BtResponse::Condition(false),
        _ => panic!("unexpected request: {request:?}"),
    });
    assert_eq!(status, LayerStatus::Success);
    assert_eq!(complete_requests(&requests).len(), 1);
}

#[test]
fn sequence_and_selector_short_circuit_and_reactivate_from_zero() {
    let mut sequence_runtime = BtRegionRuntime::new(&sequence(vec![condition(0), condition(1)]));
    let mut evaluated = Vec::new();
    let (status, _) = tick(&mut sequence_runtime, 0.1, |request| match request {
        BtRequest::Condition { leaf, .. } => {
            evaluated.push(leaf.index());
            BtResponse::Condition(false)
        }
        _ => panic!("unexpected request: {request:?}"),
    });
    assert_eq!(status, LayerStatus::Failure);
    assert_eq!(evaluated, vec![0]);

    let (status, _) = tick(&mut sequence_runtime, 0.1, |request| match request {
        BtRequest::Condition { leaf, .. } => {
            evaluated.push(leaf.index());
            BtResponse::Condition(false)
        }
        _ => panic!("unexpected request: {request:?}"),
    });
    assert_eq!(status, LayerStatus::Failure);
    assert_eq!(evaluated, vec![0, 0]);

    let mut selector_runtime = BtRegionRuntime::new(&selector(vec![condition(0), condition(1)]));
    let mut evaluated = Vec::new();
    let (status, _) = tick(&mut selector_runtime, 0.1, |request| match request {
        BtRequest::Condition { leaf, .. } => {
            evaluated.push(leaf.index());
            BtResponse::Condition(true)
        }
        _ => panic!("unexpected request: {request:?}"),
    });
    assert_eq!(status, LayerStatus::Success);
    assert_eq!(evaluated, vec![0]);
}

#[test]
fn parallel_visits_all_unfinished_children_then_cancels_left_to_right() {
    let root = parallel(
        ParallelPolicy::RequireOne,
        vec![condition(0), task(1), task(2)],
    );
    let mut runtime = BtRegionRuntime::new(&root);
    let (status, requests) = tick(&mut runtime, 0.25, |request| match request {
        BtRequest::Condition { .. } => BtResponse::Condition(true),
        BtRequest::Task { .. } => BtResponse::Task(LayerStatus::Running),
        BtRequest::LeafAbort { .. } => BtResponse::LeafAbortDelivered,
        _ => panic!("unexpected request: {request:?}"),
    });

    assert_eq!(status, LayerStatus::Success);
    assert_eq!(
        requests,
        vec![
            BtRequest::Condition {
                leaf: LeafId::from_index(0),
                just_entered: false,
            },
            BtRequest::Task {
                node: BtRuntimeNodeId::from_index(2),
                leaf: LeafId::from_index(1),
                just_entered: true,
            },
            BtRequest::Task {
                node: BtRuntimeNodeId::from_index(3),
                leaf: LeafId::from_index(2),
                just_entered: true,
            },
            BtRequest::LeafAbort {
                node: BtRuntimeNodeId::from_index(2),
                leaf: LeafId::from_index(1),
            },
            BtRequest::LeafAbort {
                node: BtRuntimeNodeId::from_index(3),
                leaf: LeafId::from_index(2),
            },
            BtRequest::Complete(crate::bt::BtCompletion::Tick(LayerStatus::Success)),
        ]
    );
}

#[test]
fn parallel_policies_resolve_only_after_the_full_visit() {
    let cases = [
        (
            ParallelPolicy::RequireOne,
            vec![false, false],
            LayerStatus::Failure,
        ),
        (
            ParallelPolicy::RequireAll,
            vec![true, false],
            LayerStatus::Failure,
        ),
        (
            ParallelPolicy::RequireAll,
            vec![true, true],
            LayerStatus::Success,
        ),
    ];

    for (policy, values, expected) in cases {
        let root = parallel(policy, vec![condition(0), condition(1)]);
        let mut runtime = BtRegionRuntime::new(&root);
        let mut visited = Vec::new();
        let (status, _) = tick(&mut runtime, 0.1, |request| match request {
            BtRequest::Condition { leaf, .. } => {
                visited.push(leaf.index());
                BtResponse::Condition(values[leaf.index()])
            }
            _ => panic!("unexpected request: {request:?}"),
        });
        assert_eq!(status, expected);
        assert_eq!(visited, vec![0, 1]);
    }
}

#[test]
fn parallel_does_not_retick_completed_children() {
    let root = parallel(ParallelPolicy::RequireAll, vec![task(0), task(1)]);
    let mut runtime = BtRegionRuntime::new(&root);
    let mut first_calls = 0;
    let mut second_calls = 0;

    let (status, _) = tick(&mut runtime, 0.1, |request| match request {
        BtRequest::Task { leaf, .. } if leaf.index() == 0 => {
            first_calls += 1;
            BtResponse::Task(LayerStatus::Success)
        }
        BtRequest::Task { leaf, .. } if leaf.index() == 1 => {
            second_calls += 1;
            BtResponse::Task(LayerStatus::Running)
        }
        _ => panic!("unexpected request: {request:?}"),
    });
    assert_eq!(status, LayerStatus::Running);

    let (status, _) = tick(&mut runtime, 0.1, |request| match request {
        BtRequest::Task { leaf, .. } if leaf.index() == 1 => {
            second_calls += 1;
            BtResponse::Task(LayerStatus::Success)
        }
        _ => panic!("unexpected request: {request:?}"),
    });
    assert_eq!(status, LayerStatus::Success);
    assert_eq!((first_calls, second_calls), (1, 2));
}

#[test]
fn parallel_reactivation_clears_completed_children() {
    let root = parallel(ParallelPolicy::RequireAll, vec![condition(0), condition(1)]);
    let mut runtime = BtRegionRuntime::new(&root);
    let mut visited = Vec::new();

    for _ in 0..2 {
        let (status, _) = tick(&mut runtime, 0.1, |request| match request {
            BtRequest::Condition { leaf, .. } => {
                visited.push(leaf.index());
                BtResponse::Condition(true)
            }
            _ => panic!("unexpected request: {request:?}"),
        });
        assert_eq!(status, LayerStatus::Success);
    }

    assert_eq!(visited, vec![0, 1, 0, 1]);
}
