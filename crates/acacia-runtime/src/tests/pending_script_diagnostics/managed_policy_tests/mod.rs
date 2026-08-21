use super::*;

#[test]
fn frame_policy_reports_only_recoverable_unroutable_scripts() {
    assert_eq!(
        frame_routing_diagnostic(Err(PendingScriptRoutingError::Unroutable(
            "missing factory".to_owned()
        ))),
        Some("missing factory".to_owned())
    );
    assert_eq!(frame_routing_diagnostic(Ok(())), None);
}

#[test]
#[should_panic(expected = "fatal pending-script routing failure: registered script omitted")]
fn frame_policy_panics_on_integrity_failure() {
    let _ = frame_routing_diagnostic(Err(PendingScriptRoutingError::Fatal(
        "registered script omitted".to_owned(),
    )));
}
