use std::path::PathBuf;

use serde_json::json;

use super::{AgenticCall, Caller, ListArguments, MAX_MESSAGE_BYTES, RunArguments, SessionRegistration};

#[test]
fn message_byte_limit_is_sixteen_mebibytes() {
    assert_eq!(MAX_MESSAGE_BYTES, 16_777_216);
}

#[test]
fn a_status_answer_names_its_session_among_what_else_it_says() {
    let registration: SessionRegistration = serde_json::from_value(json!({
        "session": "known",
        "mode": "live",
        "pid": 7,
        "project": "/work/game",
        "jobs": [],
        "readiness": "ready",
    }))
    .unwrap();
    assert_eq!(
        registration,
        SessionRegistration {
            session: "known".into(),
            mode: "live".into(),
            pid: Some(7),
            project: Some(PathBuf::from("/work/game")),
            socket: None,
        }
    );
}

#[test]
fn run_arguments_resolve_single_operation_and_batch_calls() {
    let default_args = RunArguments {
        operation: Some("Acacia.Editor.Session.Status".into()),
        ..Default::default()
    };
    assert_eq!(
        default_args.calls().unwrap(),
        vec![AgenticCall {
            operation: "Acacia.Editor.Session.Status".into(),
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
        operation: "Acacia.Editor.Session.Status".into(),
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
            operation: Some("Acacia.Editor.Session.Status".into()),
            batch: Some(batch),
            ..Default::default()
        },
        RunArguments {
            batch: Some(Vec::new()),
            ..Default::default()
        },
        RunArguments {
            operation: Some("Acacia.Editor.Session.Status".into()),
            args: Some(json!([1, 2])),
            ..Default::default()
        },
    ] {
        assert_eq!(invalid.calls().unwrap_err().code, "invalid_arguments");
    }
}

#[test]
fn a_client_caller_is_the_default_and_stays_off_the_wire() {
    assert_eq!(Caller::default(), Caller::Client);
    assert_eq!(
        serde_json::to_value(ListArguments::default()).unwrap().get("caller"),
        None
    );
    assert_eq!(
        serde_json::to_value(RunArguments::default()).unwrap().get("caller"),
        None
    );
    let list: ListArguments = serde_json::from_value(json!({"caller":"client"})).unwrap();
    assert_eq!(list.caller, Caller::Client);
}

#[cfg(feature = "acacia-agent")]
#[test]
fn an_agent_caller_travels_in_list_and_run_arguments() {
    let list = ListArguments {
        caller: Caller::Agent,
        ..Default::default()
    };
    assert_eq!(serde_json::to_value(&list).unwrap()["caller"], "agent");
    let run: RunArguments = serde_json::from_value(json!({"operation":"x","caller":"agent"})).unwrap();
    assert_eq!(run.caller, Caller::Agent);
}

#[cfg(not(feature = "acacia-agent"))]
#[test]
fn a_build_without_the_agent_package_rejects_an_agent_caller() {
    assert!(serde_json::from_value::<ListArguments>(json!({"caller":"agent"})).is_err());
    assert!(serde_json::from_value::<RunArguments>(json!({"operation":"x","caller":"agent"})).is_err());
}
