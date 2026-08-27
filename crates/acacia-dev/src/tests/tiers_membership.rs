#[test]
fn linux_and_all_steps_keep_dogfood_backend_conformance() {
    for (tier, steps) in [("linux", linux_steps()), ("all", all_steps())] {
        assert!(
            steps
                .iter()
                .any(|step| step.id.as_str() == "dogfood.backend-conformance"),
            "{tier} steps must keep dogfood backend conformance"
        );
    }
}

#[test]
fn linux_and_all_steps_keep_network_impairment() {
    for (tier, steps) in [("linux", linux_steps()), ("all", all_steps())] {
        assert!(
            steps
                .iter()
                .any(|step| step.id.as_str() == "net.impairment"),
            "{tier} steps must keep network impairment conformance"
        );
    }
    assert!(
        !mac_steps()
            .iter()
            .any(|step| step.id.as_str() == "net.impairment"),
        "mac steps must exclude network impairment conformance"
    );
}
