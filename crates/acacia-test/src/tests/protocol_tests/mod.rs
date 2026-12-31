use super::*;
use serde_json::json;

#[test]
fn start_request_carries_the_selected_case_and_isolated_directories() {
    let request = WorkerRequestEnvelope {
        id: 81,
        request: WorkerRequest::Session(TestSessionRequest::Start {
            project_root: "/projects/game".into(),
            id: "movement::walk".into(),
            options: Box::new(TestOptions {
                frame_delta: 0.01,
                max_frames: 7,
                ..Default::default()
            }),
            artifact_root: "/runs/one/evidence".into(),
            user_root: "/runs/one/user".into(),
            update_baselines: true,
            import_worker: Some("/install/acacia-import-worker".into()),
        }),
    };
    let bytes = serde_json::to_vec(&request).unwrap();
    let decoded: WorkerRequestEnvelope = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(decoded.id, 81);
    let WorkerRequest::Session(TestSessionRequest::Start {
        project_root,
        id,
        options,
        artifact_root,
        user_root,
        update_baselines,
        import_worker,
    }) = decoded.request
    else {
        panic!("start request was lost")
    };
    assert_eq!(project_root.to_str(), Some("/projects/game"));
    assert_eq!(id, "movement::walk");
    assert_eq!(options.frame_delta, 0.01);
    assert_eq!(options.max_frames, 7);
    assert_ne!(artifact_root, user_root);
    assert_eq!(user_root.to_str(), Some("/runs/one/user"));
    assert!(update_baselines);
    assert_eq!(
        import_worker.as_deref(),
        Some(std::path::Path::new("/install/acacia-import-worker"))
    );
}

#[test]
fn progress_transports_evidence_without_claiming_case_completion() {
    let response = WorkerResponseEnvelope {
        id: Some(82),
        response: WorkerResponse::Session(Ok(TestSessionResponse::Progress {
            state: TestProgress {
                status: TestStatus::Running,
                frames: 2,
                fixed_ticks: 1,
                failures: Vec::new(),
                logs: Vec::new(),
                commands: vec![
                    TestCommand::Observe {
                        name: "position".into(),
                        value: json!([1, 2]),
                    },
                    TestCommand::AttachText {
                        name: "state.txt".into(),
                        text: "ready".into(),
                    },
                ],
            },
        })),
    };
    let bytes = serde_json::to_vec(&response).unwrap();
    let decoded: WorkerResponseEnvelope = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(decoded.id, Some(82));
    let WorkerResponse::Session(Ok(TestSessionResponse::Progress { state })) = decoded.response else {
        panic!("progress response was lost")
    };
    assert_eq!(state.status, TestStatus::Running);
    assert_eq!((state.frames, state.fixed_ticks), (2, 1));
    assert_eq!(state.commands.len(), 2);
    assert_eq!(
        state.commands[0],
        TestCommand::Observe {
            name: "position".into(),
            value: json!([1, 2]),
        }
    );
}

#[test]
fn shutdown_failure_retains_a_response_id_and_cleanup_diagnostic() {
    let response = WorkerResponseEnvelope {
        id: Some(83),
        response: WorkerResponse::Stopped(Err(TestFailure::new(
            FailureKind::Infrastructure,
            "descendant cleanup failed",
        ))),
    };
    let decoded: WorkerResponseEnvelope = serde_json::from_slice(&serde_json::to_vec(&response).unwrap()).unwrap();
    assert_eq!(decoded.id, Some(83));
    let WorkerResponse::Stopped(Err(failure)) = decoded.response else {
        panic!("lost failure")
    };
    assert_eq!(failure.kind, FailureKind::Infrastructure);
    assert_eq!(failure.message, "descendant cleanup failed");
}

#[test]
fn failures_preserve_json_payloads_and_missing_field_defaults() {
    let wire = json!({
        "kind": "assertion", "message": "position differs",
        "expected": { "position": [1, 2], "visible": true },
        "actual": { "position": [1, 3], "visible": null },
        "source": { "file": "tests/movement.rs", "line": 12 },
        "frame": 7, "fixed_tick": 4
    });
    let failure: TestFailure = serde_json::from_value(wire.clone()).unwrap();
    assert_eq!(failure.expected.as_deref(), Some(&wire["expected"]));
    assert_eq!(failure.actual.as_deref(), Some(&wire["actual"]));
    assert_eq!(serde_json::to_value(failure).unwrap(), wire);

    let failure: TestFailure = serde_json::from_value(json!({ "kind": "setup", "message": "no fixture" })).unwrap();
    assert_eq!(
        serde_json::to_value(failure).unwrap(),
        json!({
            "kind": "setup", "message": "no fixture", "expected": null,
            "actual": null, "source": null, "frame": null, "fixed_tick": null
        })
    );
}

#[test]
fn terminal_worker_responses_preserve_the_wire_envelope() {
    let descriptor: TestDescriptor = serde_json::from_value(json!({
        "id": "movement::walk", "name": "walk", "language": "rust",
        "source": { "file": "tests/movement.rs", "line": 12 }
    }))
    .unwrap();
    let failure = json!({
        "kind": "assertion", "message": "position differs", "expected": [1, 2],
        "actual": [1, 3], "source": null, "frame": 7, "fixed_tick": 4
    });
    let result = json!({
        "descriptor": descriptor, "status": "failed", "frames": 7,
        "fixed_ticks": 4, "elapsed_ms": 3, "failures": [failure],
        "observations": [], "measurements": [], "artifacts": ["position.json"],
        "logs": [{ "frame": 7, "level": "info", "message": "moved" }]
    });
    for response in [
        json!({ "Session": { "Ok": { "op": "finished", "result": result } } }),
        json!({ "Session": { "Ok": { "op": "rejected", "failure": failure } } }),
        json!({ "Session": { "Err": failure } }),
        json!({ "Evidence": { "Err": failure } }),
        json!({ "Stopped": { "Err": failure } }),
    ] {
        let wire = json!({ "id": 84, "response": response });
        let decoded: WorkerResponseEnvelope = serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(serde_json::to_value(decoded).unwrap(), wire);
    }
}
