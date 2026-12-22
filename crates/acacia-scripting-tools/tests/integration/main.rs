//! The messages every language must read and write the same way. The C# side
//! reads this same fixture in the C# route provider tests, which is what keeps the
//! contract language neutral.

use std::cell::RefCell;

use acacia_scripting_tools::{
    validate_script_route_name, AgenticCall, AgenticInvocation, AgenticOutcome, AgenticProvider, RouteDescriptor,
    RouteError, RouteKind, RouteRequest, RouteScope,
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
        RouteRequest::List,
        RouteRequest::Start {
            id: "job".into(),
            call: AgenticCall {
                operation: "Fixture.Editor.Session.Echo".into(),
                args: json!({ "value": "kept" }),
            },
        },
        RouteRequest::Poll { id: "job".into() },
        RouteRequest::Cancel { id: "job".into() },
        RouteRequest::Abandon { id: "job".into() },
    ];
    assert_eq!(messages.len(), expected.len());
    for (message, request) in messages.iter().zip(expected) {
        assert_eq!(serde_json::to_value(&request).unwrap(), *message);
        assert_eq!(
            serde_json::from_value::<RouteRequest>(message.clone()).unwrap(),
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
        let request: RouteRequest = serde_json::from_value(message.clone()).unwrap();
        assert_eq!(request.operation(), message["operation"]);
        assert_eq!(request.arguments(), message["arguments"]);
        assert_eq!(
            RouteRequest::from_parts(request.operation(), &request.arguments()).unwrap(),
            request
        );
    }
}

#[test]
fn an_unknown_operation_is_an_invalid_request() {
    let error = RouteRequest::from_parts("routeExplode", &Value::Null).unwrap_err();
    assert_eq!(error.code, "invalid_request");
}

#[test]
fn answers_round_trip_the_shared_messages() {
    let fixture = fixture();
    let invocations: Vec<AgenticInvocation> = serde_json::from_value(fixture["invocations"].clone()).unwrap();
    assert_eq!(
        invocations,
        [
            AgenticInvocation::Pending,
            AgenticInvocation::Complete {
                outcome: AgenticOutcome::Success { value: json!("kept") },
            },
            AgenticInvocation::Complete {
                outcome: AgenticOutcome::Failure {
                    error: RouteError::new("cancelled", "Invocation cancelled"),
                },
            },
            AgenticInvocation::Complete {
                outcome: AgenticOutcome::Failure {
                    error: RouteError::new("abandoned", "The invocation ignored cancellation and was abandoned"),
                },
            },
        ]
    );
    assert_eq!(serde_json::to_value(&invocations).unwrap(), fixture["invocations"]);

    let descriptors: Vec<RouteDescriptor> = serde_json::from_value(fixture["descriptors"].clone()).unwrap();
    assert_eq!(descriptors.len(), 2);
    assert_eq!(
        (descriptors[0].scope, descriptors[0].kind, descriptors[0].agent),
        (RouteScope::Session, RouteKind::Query, true)
    );
    assert_eq!(
        (descriptors[1].scope, descriptors[1].kind, descriptors[1].agent),
        (RouteScope::Window, RouteKind::Mutation, false)
    );
    assert_eq!(serde_json::to_value(&descriptors).unwrap(), fixture["descriptors"]);
}

/// A descriptor without a scope or an agent mark is refused, so a language
/// cannot leave a route's reach to a default.
#[test]
fn a_descriptor_needs_its_scope_and_agent_mark() {
    let mut descriptor = fixture()["descriptors"][0].clone();
    descriptor.as_object_mut().unwrap().remove("scope");
    assert!(serde_json::from_value::<RouteDescriptor>(descriptor).is_err());
    let mut descriptor = fixture()["descriptors"][0].clone();
    descriptor.as_object_mut().unwrap().remove("agent");
    assert!(serde_json::from_value::<RouteDescriptor>(descriptor).is_err());
    let mut descriptor = fixture()["descriptors"][0].clone();
    descriptor["scope"] = json!("everywhere");
    assert!(serde_json::from_value::<RouteDescriptor>(descriptor).is_err());
}

/// The scope names on the wire are the ones the route registry prints.
#[test]
fn scopes_spell_as_the_registry_does() {
    for scope in [
        RouteScope::Launcher,
        RouteScope::Project,
        RouteScope::Session,
        RouteScope::Window,
    ] {
        assert_eq!(serde_json::to_value(scope).unwrap(), scope.as_str());
    }
}

/// A language that answers in the wrong shape is reported, not trusted.
#[test]
fn a_provider_decodes_answers_and_reports_the_wrong_shape() {
    struct Scripted(RefCell<Vec<Value>>);
    impl AgenticProvider for Scripted {
        fn call(&self, _request: &RouteRequest) -> Result<Value, RouteError> {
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

    assert_eq!(provider.list().unwrap()[0].name, "Fixture.Editor.Session.Echo");
    let poll = RouteRequest::Poll { id: "job".into() };
    assert_eq!(provider.invoke(&poll).unwrap(), AgenticInvocation::Pending);
    assert_eq!(provider.invoke(&poll).unwrap_err().code, "invalid_result");
    assert_eq!(provider.list().unwrap_err().code, "invalid_descriptor");
}

/// The names each language refuses at its declaration. The C# source generator
/// reads the same cases.
#[test]
fn script_route_names_are_judged_as_the_shared_cases_say() {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Case {
        name: String,
        scope: RouteScope,
        valid: bool,
    }
    let cases: Vec<Case> = serde_json::from_str(include_str!("../fixtures/route_names.json")).unwrap();
    for scope in ["launcher", "project", "session", "window"] {
        for valid in [true, false] {
            assert!(
                cases
                    .iter()
                    .any(|case| case.scope.as_str() == scope && case.valid == valid),
                "no {scope} case has the verdict {valid}"
            );
        }
    }
    for Case { name, scope, valid } in cases {
        let judged = validate_script_route_name(&name, scope);
        assert_eq!(judged.is_ok(), valid, "{name} in {}: {judged:?}", scope.as_str());
        if let Err(error) = judged {
            assert_eq!(error.code, "invalid_name", "{name}");
        }
    }
}

/// A refusal says which part of the name is wrong.
#[test]
fn a_refused_script_route_name_says_why() {
    for (name, scope, reason) in [
        (
            "MyStudio.Project.Build",
            RouteScope::Session,
            "`<Owner>.Editor.Session.<Operation>`",
        ),
        ("Acacia.Project.Build", RouteScope::Project, "the engine's owner"),
        ("MyStudio.Project.A.B.C", RouteScope::Project, "3 segments"),
        ("MyStudio.Project.build", RouteScope::Project, "`build`"),
        (
            "MyStudio.Project.Project.Build",
            RouteScope::Project,
            "repeats its scope",
        ),
    ] {
        let error = validate_script_route_name(name, scope).unwrap_err();
        assert!(error.message.contains(reason), "{name}: {}", error.message);
    }
}
