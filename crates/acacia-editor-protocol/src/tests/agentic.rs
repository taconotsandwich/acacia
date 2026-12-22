use std::path::PathBuf;

use serde_json::json;

use acacia_scripting_tools::RouteError;

use super::{
    AgenticCall, Caller, DEFAULT_RUN_MAX_BYTES, ListArguments, MAX_MESSAGE_BYTES, MAX_RUN_MAX_BYTES, MIN_RUN_MAX_BYTES,
    ObserveArguments, RunArguments, SessionRegistration,
};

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
fn what_a_caller_left_out_stays_off_the_wire_and_a_client_caller_is_the_default() {
    assert_eq!(serde_json::to_value(ListArguments::default()).unwrap(), json!({}));
    assert_eq!(serde_json::to_value(RunArguments::default()).unwrap(), json!({}));
    assert_eq!(serde_json::to_value(ObserveArguments::default()).unwrap(), json!({}));
    let guarded = json!({"operation":"x","maxBytes":4096,"atomic":true,"expectRevision":0,"readOnly":true});
    let run: RunArguments = serde_json::from_value(guarded.clone()).unwrap();
    assert_eq!(serde_json::to_value(run).unwrap(), guarded);
    assert_eq!(Caller::default(), Caller::Client);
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

fn tools() -> Vec<acacia_scripting_tools::RouteDescriptor> {
    use acacia_scripting_tools::{RouteDescriptor, RouteKind, RouteScope};
    ["Alpha.One", "Alpha.Two", "Beta.One"]
        .map(|name| RouteDescriptor {
            name: name.into(),
            description: format!("The {name} tool."),
            scope: RouteScope::Launcher,
            kind: RouteKind::Query,
            agent: true,
            input_schema: json!({}),
            output_schema: json!({}),
        })
        .to_vec()
}

#[test]
fn list_tools_narrows_by_query_and_pages() {
    crate::ensure_editor_registry_with(|_| {});
    let list = |args: serde_json::Value| {
        let args: ListArguments = serde_json::from_value(args).unwrap();
        super::list_tools(&args, tools(), |tool| tool, |name| RouteError::new("missing", name))
    };
    let all = list(json!({"limit": 2})).unwrap();
    assert_eq!(all["total"], 3);
    assert_eq!(all["nextOffset"], 2);
    assert_eq!(all["tools"][0]["name"], "Alpha.One");
    let rest = list(json!({"limit": 2, "offset": 2})).unwrap();
    assert_eq!(rest["tools"].as_array().unwrap().len(), 1);
    assert!(rest["nextOffset"].is_null());
    assert_eq!(list(json!({"query": "BETA"})).unwrap()["total"], 1);
    assert!(list(json!({"operation": "Alpha.Two", "schema": true})).unwrap()["tools"][0]["inputSchema"].is_object());
    assert_eq!(list(json!({"operation": "Nope"})).unwrap_err().message, "Nope");
    assert_eq!(list(json!({"limit": 0})).unwrap_err().code, "invalid_arguments");
}

#[test]
fn the_text_budget_of_a_run_is_in_bounds() {
    let budget = |max_bytes| {
        RunArguments {
            max_bytes,
            ..Default::default()
        }
        .bounded_max_bytes()
    };
    assert_eq!(budget(None), Ok(DEFAULT_RUN_MAX_BYTES));
    for bytes in [MIN_RUN_MAX_BYTES, MAX_RUN_MAX_BYTES] {
        assert_eq!(budget(Some(bytes)), Ok(bytes));
    }
    for bytes in [MIN_RUN_MAX_BYTES - 1, MAX_RUN_MAX_BYTES + 1] {
        assert_eq!(budget(Some(bytes)).unwrap_err().code, "invalid_arguments");
    }
}
