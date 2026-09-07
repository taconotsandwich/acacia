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

#[test]
fn headless_gate_executes_the_promoted_script_rs_and_ecs_suites() {
    let steps = headless_validation_steps();
    for id in [
        "fast.editor-runtime-tests",
        "acceptance.automated-headless-scenarios",
    ] {
        assert!(
            steps.iter().any(|step| step.id.as_str() == id),
            "the headless gate must keep executing {id}"
        );
    }

    let ecs = steps
        .iter()
        .find(|step| step.id.as_str() == "fast.ecs-tests")
        .expect("the headless gate must execute the ECS suite");
    assert_eq!(
        ecs.args,
        vec!["test", "-p", "acacia-ecs", "--features", "dimension-2d"]
    );
    assert_eq!(
        promoted_suite_targets(ecs),
        vec![
            CargoTestTarget::Lib,
            CargoTestTarget::IntegrationTest("integration"),
            CargoTestTarget::IntegrationTest("transform_2d"),
            CargoTestTarget::DocTests("acacia_ecs"),
        ]
    );

    let script_rs = steps
        .iter()
        .find(|step| step.id.as_str() == "fast.script-rs-tests")
        .expect("the headless gate must execute the Rust scripting suite");
    // acacia-script-rs links the ECS with `default-features = false` and
    // forwards no `parallel`, so without this dependency feature the step
    // would compile the sequential executor and its parallel-runner tests
    // would report the command's configuration rather than the code.
    assert_eq!(
        script_rs.args,
        vec![
            "test",
            "-p",
            "acacia-script-rs",
            "--features",
            "acacia-ecs/parallel",
        ]
    );
    assert_eq!(
        promoted_suite_targets(script_rs),
        vec![
            CargoTestTarget::Lib,
            CargoTestTarget::IntegrationTest("plugin"),
            CargoTestTarget::IntegrationTest("data_only"),
            CargoTestTarget::DocTests("acacia_script_rs"),
        ]
    );

    // A promoted package leaves the generated breadth partition, so each suite
    // is executed once by a reviewed command instead of twice under two.
    let catalog = all_steps();
    for id in ["breadth.acacia-ecs", "breadth.acacia-script-rs"] {
        assert!(
            !catalog.iter().any(|step| step.id.as_str() == id),
            "{id} must not be generated for a named-step package"
        );
    }
}

fn promoted_suite_targets(step: &Step) -> Vec<CargoTestTarget> {
    let EvidencePolicy::LibtestTarget(target) = &step.evidence_policy else {
        panic!(
            "{} must qualify on exact libtest evidence",
            step.id.as_str()
        );
    };
    assert!(
        target.selection.package_wide,
        "{} must claim Cargo's whole package-wide target set",
        step.id.as_str()
    );
    target
        .required_suites
        .iter()
        .map(|suite| suite.target)
        .collect()
}
