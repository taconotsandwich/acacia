use super::*;
use crate::routes::{api, route_spec};

fn registry() {
    crate::ensure_editor_registry_with(|_| {});
}

fn descriptor(api: &str) -> RouteDescriptor {
    super::super::route_descriptor(route_spec(api).unwrap())
}

#[test]
fn a_reader_reaches_queries_and_no_command() {
    registry();
    let reader = Access::of(&RunArguments {
        read_only: true,
        ..Default::default()
    });
    assert!(reader.refusal(&descriptor(api::PROJECT_DOCTOR)).is_none());
    let refusal = reader.refusal(&descriptor(api::PROJECT_BUILD)).unwrap();
    assert_eq!(refusal.code, "read_only");
    assert!(refusal.message.contains(api::PROJECT_BUILD));
    assert!(
        Access::of(&RunArguments::default())
            .refusal(&descriptor(api::PROJECT_BUILD))
            .is_none()
    );
}

#[cfg(feature = "acacia-agent")]
#[test]
fn an_agent_is_told_a_route_is_not_for_agents_before_it_is_told_it_may_only_read() {
    registry();
    let agent = Access::of(&RunArguments {
        read_only: true,
        caller: Caller::Agent,
        ..Default::default()
    });
    assert_eq!(
        agent.refusal(&descriptor(api::LAUNCHER_FOCUS)).unwrap().code,
        "not_for_agents"
    );
    assert_eq!(
        agent.refusal(&descriptor(api::PROJECT_BUILD)).unwrap().code,
        "read_only"
    );
}

#[test]
fn arguments_of_other_types_than_the_spec_declares_are_refused() {
    registry();
    let spec = route_spec(api::EDITOR_SESSION_JOBS_CANCEL).unwrap();
    let request = check_arguments(spec, &json!({"jobId": "known:1"})).unwrap();
    assert_eq!(request.api, spec.api);
    assert_eq!(
        decode_arguments::<Value>(&request).unwrap(),
        json!({"jobId": "known:1"})
    );
    for args in [json!({"jobId": 1}), json!({"unknown": true}), json!([])] {
        let refusal = check_arguments(spec, &args).unwrap_err();
        assert_eq!(refusal.code, "invalid_arguments", "{args}");
    }
    let refusal = decode_arguments::<RunArguments>(&request).unwrap_err();
    assert_eq!(refusal.code, "invalid_arguments");
}

#[test]
fn a_refusal_reads_back_out_of_its_response_and_nothing_else_does() {
    let refusal = RouteError::new("busy", "Later");
    let refused = response(Err(refusal.clone()));
    assert_eq!(refused.error.as_ref().unwrap().message, "busy: Later");
    assert_eq!(refusal_of(&refused), Some(refusal.clone()));

    let answered = response(Ok(json!({"error": refusal})));
    assert!(answered.is_success());
    assert_eq!(refusal_of(&answered), None);

    let failed = response(Ok(json!({"failed": true, "status": "failed"})));
    assert!(!failed.is_success());
    assert_eq!(refusal_of(&failed), None);
    assert_eq!(
        refusal_of(&EditorHostResponse::error(EditorHostErrorKind::State, "gone")),
        None
    );
}
