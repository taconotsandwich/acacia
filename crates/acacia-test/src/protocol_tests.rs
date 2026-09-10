use super::*;
use serde_json::json;

#[test]
fn start_request_carries_the_selected_case_and_isolated_directories() {
    let request = WorkerRequestEnvelope {
        id: 81,
        request: WorkerRequest::Session(TestSessionRequest::Start {
            project_root: "/projects/game".into(),
            id: "movement::walk".into(),
            options: TestOptions {
                frame_delta_secs: 0.01,
                max_frames: 7,
                ..Default::default()
            },
            artifact_root: "/runs/one/evidence".into(),
            user_root: "/runs/one/user".into(),
            update_baselines: true,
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
    }) = decoded.request
    else {
        panic!("start request was lost")
    };
    assert_eq!(project_root.to_str(), Some("/projects/game"));
    assert_eq!(id, "movement::walk");
    assert_eq!(options.frame_delta_secs, 0.01);
    assert_eq!(options.max_frames, 7);
    assert_ne!(artifact_root, user_root);
    assert_eq!(user_root.to_str(), Some("/runs/one/user"));
    assert!(update_baselines);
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
    let WorkerResponse::Session(Ok(TestSessionResponse::Progress { state })) = decoded.response
    else {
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
    let decoded: WorkerResponseEnvelope =
        serde_json::from_slice(&serde_json::to_vec(&response).unwrap()).unwrap();
    assert_eq!(decoded.id, Some(83));
    let WorkerResponse::Stopped(Err(failure)) = decoded.response else {
        panic!("lost failure")
    };
    assert_eq!(failure.kind, FailureKind::Infrastructure);
    assert_eq!(failure.message, "descendant cleanup failed");
}
