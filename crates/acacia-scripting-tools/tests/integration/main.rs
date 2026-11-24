//! The messages every language must read and write the same way. The C# side
//! reads this same fixture in `AgenticToolTests`, which is what keeps the
//! contract language neutral.

use std::cell::RefCell;

use acacia_scripting_tools::{
    AgenticCall, AgenticError, AgenticInvocation, AgenticOutcome, AgenticProvider, AgenticRequest,
    AgenticToolDescriptor, AgenticToolKind,
};
use serde_json::{json, Value};

fn fixture() -> Value {
    serde_json::from_str(include_str!("../fixtures/provider_messages.json")).unwrap()
}

#[test]
fn requests_round_trip_the_shared_messages() {
    let fixture = fixture();
    let messages = fixture["requests"].as_array().unwrap();
    let expected = [
        AgenticRequest::List,
        AgenticRequest::Start {
            id: "job".into(),
            call: AgenticCall {
                operation: "fixture.echo".into(),
                args: json!({ "value": "kept" }),
            },
        },
        AgenticRequest::Poll { id: "job".into() },
        AgenticRequest::Cancel { id: "job".into() },
        AgenticRequest::Abandon { id: "job".into() },
    ];
    assert_eq!(messages.len(), expected.len());
    for (message, request) in messages.iter().zip(expected) {
        assert_eq!(serde_json::to_value(&request).unwrap(), *message);
        assert_eq!(
            serde_json::from_value::<AgenticRequest>(message.clone()).unwrap(),
            request
        );
    }
}

/// A transport that carries the operation and its arguments apart loses
/// nothing, including the null arguments of a list.
#[test]
fn requests_rebuild_from_their_parts() {
    let fixture = fixture();
    for message in fixture["requests"].as_array().unwrap() {
        let request: AgenticRequest = serde_json::from_value(message.clone()).unwrap();
        assert_eq!(request.operation(), message["operation"]);
        assert_eq!(request.arguments(), message["arguments"]);
        assert_eq!(
            AgenticRequest::from_parts(request.operation(), &request.arguments()).unwrap(),
            request
        );
    }
}

#[test]
fn an_unknown_operation_is_an_invalid_request() {
    let error = AgenticRequest::from_parts("agenticExplode", &Value::Null).unwrap_err();
    assert_eq!(error.code, "invalid_request");
}

#[test]
fn answers_round_trip_the_shared_messages() {
    let fixture = fixture();
    let invocations: Vec<AgenticInvocation> =
        serde_json::from_value(fixture["invocations"].clone()).unwrap();
    assert_eq!(
        invocations,
        [
            AgenticInvocation::Pending,
            AgenticInvocation::Complete {
                outcome: AgenticOutcome::Success {
                    value: json!("kept")
                },
            },
            AgenticInvocation::Complete {
                outcome: AgenticOutcome::Failure {
                    error: AgenticError::new("cancelled", "Invocation cancelled"),
                },
            },
            AgenticInvocation::Complete {
                outcome: AgenticOutcome::Failure {
                    error: AgenticError::new(
                        "abandoned",
                        "The invocation ignored cancellation and was abandoned"
                    ),
                },
            },
        ]
    );
    assert_eq!(
        serde_json::to_value(&invocations).unwrap(),
        fixture["invocations"]
    );

    let descriptors: Vec<AgenticToolDescriptor> =
        serde_json::from_value(fixture["descriptors"].clone()).unwrap();
    assert_eq!(descriptors[0].kind, AgenticToolKind::Query);
    assert_eq!(
        serde_json::to_value(&descriptors).unwrap(),
        fixture["descriptors"]
    );
}

/// A language that answers in the wrong shape is reported, not trusted.
#[test]
fn a_provider_decodes_answers_and_reports_the_wrong_shape() {
    struct Scripted(RefCell<Vec<Value>>);
    impl AgenticProvider for Scripted {
        fn call(&self, _request: &AgenticRequest) -> Result<Value, AgenticError> {
            Ok(self.0.borrow_mut().remove(0))
        }
    }
    let fixture = fixture();
    let provider = Scripted(RefCell::new(vec![
        fixture["descriptors"].clone(),
        fixture["invocations"][0].clone(),
        json!({ "status": "lost" }),
        json!("not a list"),
    ]));

    assert_eq!(provider.list().unwrap()[0].name, "fixture.echo");
    let poll = AgenticRequest::Poll { id: "job".into() };
    assert_eq!(provider.invoke(&poll).unwrap(), AgenticInvocation::Pending);
    assert_eq!(provider.invoke(&poll).unwrap_err().code, "invalid_result");
    assert_eq!(provider.list().unwrap_err().code, "invalid_descriptor");
}
