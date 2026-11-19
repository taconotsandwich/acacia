use crate::{BtNodeKind, LayerStatus, LeafId};

use super::{abort, complete_requests, condition, reset, run, sequence, task, tick, wait};
use crate::bt::{
    BtCompletion, BtRegionRuntime, BtRequest, BtResponse, BtRuntimeError, BtRuntimeNodeId,
};

#[test]
fn condition_and_wait_report_expected_boundaries_and_wait_abort_resets_elapsed() {
    let mut condition_runtime = BtRegionRuntime::new(&condition(0));
    let (status, requests) = tick(&mut condition_runtime, 99.0, |request| match request {
        BtRequest::Condition { just_entered, .. } => {
            assert!(!just_entered);
            BtResponse::Condition(false)
        }
        _ => panic!("unexpected request: {request:?}"),
    });
    assert_eq!(status, LayerStatus::Failure);
    assert_eq!(complete_requests(&requests).len(), 1);

    let mut wait_runtime = BtRegionRuntime::new(&wait(0.3));
    let (status, _) = tick(&mut wait_runtime, 0.3, |request| {
        panic!("wait should not yield externally: {request:?}")
    });
    assert_eq!(status, LayerStatus::Success);

    let mut wait_runtime = BtRegionRuntime::new(&wait(0.3));
    let (status, _) = tick(&mut wait_runtime, 0.2, |request| {
        panic!("wait should not yield externally: {request:?}")
    });
    assert_eq!(status, LayerStatus::Running);
    abort(&mut wait_runtime, |request| {
        panic!("unexpected request: {request:?}")
    });
    let (status, _) = tick(&mut wait_runtime, 0.1, |request| {
        panic!("wait should not yield externally: {request:?}")
    });
    assert_eq!(status, LayerStatus::Running);
}

#[test]
fn task_just_entered_tracks_activation_and_reentry() {
    let mut runtime = BtRegionRuntime::new(&task(0));
    let child_results = [
        LayerStatus::Running,
        LayerStatus::Running,
        LayerStatus::Success,
        LayerStatus::Failure,
    ];
    let expected_entries = [true, false, false, true];

    for (child_result, expected_entry) in child_results.into_iter().zip(expected_entries) {
        let (status, _) = tick(&mut runtime, 0.1, |request| match request {
            BtRequest::Task { just_entered, .. } => {
                assert_eq!(just_entered, expected_entry);
                BtResponse::Task(child_result)
            }
            _ => panic!("unexpected request: {request:?}"),
        });
        assert_eq!(status, child_result);
    }
}

#[test]
fn task_invalid_response_and_cancel_preserve_activation_until_explicit_abort() {
    let mut runtime = BtRegionRuntime::new(&task(0));
    assert_eq!(
        runtime.begin_tick(0.1),
        Ok(BtRequest::Task {
            node: BtRuntimeNodeId::from_index(0),
            leaf: LeafId::from_index(0),
            just_entered: true,
        })
    );
    assert_eq!(
        runtime.resume(BtResponse::Condition(true)),
        Err(BtRuntimeError::UnexpectedResponse)
    );
    runtime
        .cancel_operation()
        .expect("pending task should cancel");

    assert_eq!(
        runtime.begin_tick(0.1),
        Ok(BtRequest::Task {
            node: BtRuntimeNodeId::from_index(0),
            leaf: LeafId::from_index(0),
            just_entered: false,
        })
    );
    assert_eq!(
        runtime.begin_abort(),
        BtRequest::LeafAbort {
            node: BtRuntimeNodeId::from_index(0),
            leaf: LeafId::from_index(0),
        }
    );
    assert!(!runtime.nodes[0].active);
    assert_eq!(
        runtime.resume(BtResponse::LeafAbortDelivered),
        Ok(BtRequest::Complete(BtCompletion::Abort))
    );

    assert_eq!(
        runtime.begin_tick(0.1),
        Ok(BtRequest::Task {
            node: BtRuntimeNodeId::from_index(0),
            leaf: LeafId::from_index(0),
            just_entered: true,
        })
    );
}

#[test]
fn reset_tears_down_active_leaves_then_restores_initial_snapshot() {
    let root = sequence(vec![condition(0), task(1)]);
    let mut runtime = BtRegionRuntime::new(&root);
    let (status, _) = tick(&mut runtime, 0.1, |request| match request {
        BtRequest::Condition { .. } => BtResponse::Condition(true),
        BtRequest::Task { .. } => BtResponse::Task(LayerStatus::Running),
        _ => panic!("unexpected request: {request:?}"),
    });
    assert_eq!(status, LayerStatus::Running);
    assert_eq!(runtime.snapshot()[1].status, LayerStatus::Success);

    let requests = reset(&mut runtime, |request| match request {
        BtRequest::LeafAbort { .. } => BtResponse::LeafAbortDelivered,
        _ => panic!("unexpected request: {request:?}"),
    });
    assert_eq!(
        requests,
        vec![
            BtRequest::LeafAbort {
                node: BtRuntimeNodeId::from_index(2),
                leaf: LeafId::from_index(1),
            },
            BtRequest::Complete(BtCompletion::Reset),
        ]
    );
    assert!(
        runtime
            .snapshot()
            .iter()
            .all(|node| node.status == LayerStatus::Running)
    );
}

#[test]
fn run_create_ticks_immediately_uses_stable_id_and_aborts_on_terminal() {
    let mut runtime = BtRegionRuntime::new(&run(7));

    let BtRequest::RunCreate { node, region } = runtime.begin_tick(0.25).unwrap() else {
        panic!("run should create its region");
    };
    assert_eq!(node.index(), 0);
    assert_eq!(region.index(), 7);
    assert_eq!(
        runtime.resume(BtResponse::RunCreated),
        Ok(BtRequest::RunTick {
            node,
            delta_time: 0.25,
        })
    );
    assert_eq!(
        runtime.resume(BtResponse::RunStatus(LayerStatus::Running)),
        Ok(BtRequest::Complete(BtCompletion::Tick(
            LayerStatus::Running
        )))
    );

    assert_eq!(
        runtime.begin_tick(0.5),
        Ok(BtRequest::RunTick {
            node,
            delta_time: 0.5,
        })
    );
    assert_eq!(
        runtime.resume(BtResponse::RunStatus(LayerStatus::Success)),
        Ok(BtRequest::RunAbort { node })
    );
    assert_eq!(
        runtime.resume(BtResponse::RunAborted),
        Ok(BtRequest::Complete(BtCompletion::Tick(
            LayerStatus::Success
        )))
    );

    assert_eq!(
        runtime.begin_tick(0.75),
        Ok(BtRequest::RunCreate { node, region })
    );
    assert_eq!(
        runtime.resume(BtResponse::RunCreated),
        Ok(BtRequest::RunTick {
            node,
            delta_time: 0.75,
        })
    );
    assert_eq!(runtime.begin_abort(), BtRequest::RunAbort { node });
    assert_eq!(
        runtime.resume(BtResponse::RunAborted),
        Ok(BtRequest::Complete(BtCompletion::Abort))
    );
}

#[test]
fn snapshots_are_static_preorder_and_run_is_opaque() {
    let root = sequence(vec![run(7), task(0)]);
    let runtime = BtRegionRuntime::new(&root);
    let snapshot = runtime.snapshot();
    assert_eq!(snapshot.len(), 3);
    assert_eq!(
        snapshot
            .iter()
            .map(|node| (node.path.as_str(), node.kind, node.status))
            .collect::<Vec<_>>(),
        vec![
            ("0", BtNodeKind::Sequence, LayerStatus::Running),
            ("0/0", BtNodeKind::Run, LayerStatus::Running),
            ("0/1", BtNodeKind::Task, LayerStatus::Running),
        ]
    );
}

#[test]
fn coroutine_rejects_invalid_timing_busy_starts_and_unexpected_resumes() {
    let mut runtime = BtRegionRuntime::new(&task(0));
    assert_eq!(
        runtime.begin_tick(-0.1),
        Err(BtRuntimeError::InvalidDeltaTime)
    );
    assert_eq!(
        runtime.begin_tick(f32::NAN),
        Err(BtRuntimeError::InvalidDeltaTime)
    );
    assert_eq!(
        runtime.begin_tick(f32::INFINITY),
        Err(BtRuntimeError::InvalidDeltaTime)
    );

    assert!(matches!(
        runtime.begin_tick(0.1),
        Ok(BtRequest::Task { .. })
    ));
    assert_eq!(runtime.begin_tick(0.1), Err(BtRuntimeError::Busy));
    assert_eq!(
        runtime.resume(BtResponse::Task(LayerStatus::Success)),
        Ok(BtRequest::Complete(BtCompletion::Tick(
            LayerStatus::Success
        )))
    );
    assert_eq!(
        runtime.resume(BtResponse::Task(LayerStatus::Success)),
        Err(BtRuntimeError::NotWaiting)
    );
    assert_eq!(runtime.cancel_operation(), Err(BtRuntimeError::NoOperation));
}

#[test]
fn run_runtime_identifier_is_the_static_preorder_node_id() {
    let root = sequence(vec![task(0), run(3)]);
    let mut runtime = BtRegionRuntime::new(&root);
    let (status, requests) = tick(&mut runtime, 0.2, |request| match request {
        BtRequest::Task { .. } => BtResponse::Task(LayerStatus::Success),
        BtRequest::RunCreate { .. } => BtResponse::RunCreated,
        BtRequest::RunTick { .. } => BtResponse::RunStatus(LayerStatus::Running),
        _ => panic!("unexpected request: {request:?}"),
    });
    assert_eq!(status, LayerStatus::Running);
    let run_ids = complete_requests(&requests)
        .iter()
        .filter_map(|request| match request {
            BtRequest::RunCreate { node, .. } | BtRequest::RunTick { node, .. } => Some(*node),
            _ => None,
        })
        .collect::<Vec<BtRuntimeNodeId>>();
    assert_eq!(run_ids.len(), 2);
    assert_eq!(run_ids[0], run_ids[1]);
    assert_eq!(run_ids[0].index(), 2);
}
