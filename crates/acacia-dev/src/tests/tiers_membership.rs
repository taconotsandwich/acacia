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

#[test]
fn dogfood_and_network_impairment_tiers_reserve_dotnet_output() {
    for (id, steps) in [
        ("dogfood.backend-conformance", dogfood_steps()),
        ("net.impairment", net_impairment_steps()),
    ] {
        let step = steps
            .iter()
            .find(|step| step.id.as_str() == id)
            .expect("step is missing from its own tier");
        assert!(
            step.scheduling_resources()
                .contains(&StepResource::DotnetOutput),
            "{id} drives `acacia build` over the shared in-repo MSBuild intermediate tree, \
             so it must reserve DotnetOutput or it races the other managed builds"
        );
    }
}
