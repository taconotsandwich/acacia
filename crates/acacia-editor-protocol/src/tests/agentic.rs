use std::path::Path;

use serde_json::json;

use super::{AgenticCall, AgenticJobStatus, MAX_MESSAGE_BYTES, RunArguments, session_record_path, sessions_dir};

#[test]
fn a_session_records_its_registration_inside_the_project() {
    let project = Path::new("game");
    let sessions = project.join(".acacia").join("editor").join("sessions");
    assert_eq!(sessions_dir(project), sessions);
    assert_eq!(session_record_path(project, "agent-1"), sessions.join("agent-1.json"));
}

#[test]
fn only_a_job_that_can_no_longer_change_is_terminal() {
    for status in [AgenticJobStatus::Queued, AgenticJobStatus::Running] {
        assert!(!status.is_terminal(), "{status:?}");
    }
    for status in [
        AgenticJobStatus::Succeeded,
        AgenticJobStatus::Failed,
        AgenticJobStatus::Cancelled,
        AgenticJobStatus::Abandoned,
        AgenticJobStatus::Interrupted,
    ] {
        assert!(status.is_terminal(), "{status:?}");
    }
}

#[test]
fn message_byte_limit_is_sixteen_mebibytes() {
    assert_eq!(MAX_MESSAGE_BYTES, 16_777_216);
}

#[test]
fn run_arguments_resolve_single_operation_and_batch_calls() {
    let default_args = RunArguments {
        operation: Some("session.status".into()),
        ..Default::default()
    };
    assert_eq!(
        default_args.calls().unwrap(),
        vec![AgenticCall {
            operation: "session.status".into(),
            args: json!({}),
        }]
    );

    let with_args = RunArguments {
        operation: Some("world.get".into()),
        args: Some(json!({ "node": "Root" })),
        ..Default::default()
    };
    assert_eq!(
        with_args.calls().unwrap(),
        vec![AgenticCall {
            operation: "world.get".into(),
            args: json!({ "node": "Root" }),
        }]
    );

    let batch = vec![AgenticCall {
        operation: "session.status".into(),
        args: json!({}),
    }];
    let batch_args = RunArguments {
        batch: Some(batch.clone()),
        ..Default::default()
    };
    assert_eq!(batch_args.calls().unwrap(), batch);

    for invalid in [
        RunArguments::default(),
        RunArguments {
            operation: Some("session.status".into()),
            batch: Some(batch),
            ..Default::default()
        },
        RunArguments {
            batch: Some(Vec::new()),
            ..Default::default()
        },
        RunArguments {
            operation: Some("session.status".into()),
            args: Some(json!([1, 2])),
            ..Default::default()
        },
    ] {
        assert_eq!(invalid.calls().unwrap_err().code, "invalid_arguments");
    }
}
