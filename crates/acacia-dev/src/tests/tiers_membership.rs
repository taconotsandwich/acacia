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
fn headless_ipc_suites_require_the_compiled_play_child_fixture() {
    let steps = headless_validation_steps();
    let fixture_index = steps
        .iter()
        .position(|step| step.id.as_str() == "editor.play-child-fixture")
        .expect("the headless gate must build its Play child");
    let fixture = &steps[fixture_index];
    assert_eq!(fixture.produced_artifacts.len(), 1);
    let artifact = &fixture.produced_artifacts[0];
    for id in [
        "fast.editor-play-tests",
        "fast.editor-runtime-tests",
        "fast.editor-shell-tests",
        "editor.cli-session",
    ] {
        let index = steps
            .iter()
            .position(|step| step.id.as_str() == id)
            .expect("the headless gate must execute each IPC consumer");
        assert!(fixture_index < index, "the fixture must be built before {id}");
        assert!(steps[index].required_artifacts.contains(artifact));
        assert!(steps[index]
            .workspace_env
            .contains(&("ACACIA_PLAY_CHILD_PATH", artifact.path)));
    }
    let project_play = steps
        .iter()
        .find(|step| step.id.as_str() == "editor.project-play")
        .unwrap();
    assert!(project_play
        .workspace_env
        .iter()
        .all(|(key, _)| *key != "ACACIA_PLAY_CHILD_PATH"));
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
        promoted_suite_targets(ecs, true),
        vec![
            CargoTestTarget::Lib,
            CargoTestTarget::IntegrationTest("integration"),
            CargoTestTarget::IntegrationTest("transform_2d"),
            CargoTestTarget::DocTests("acacia_ecs"),
        ]
    );

    for (id, executor) in [
        ("fast.script-rs-tests", "sequential"),
        ("fast.script-rs-parallel-tests", "parallel"),
    ] {
        let script_rs = steps
            .iter()
            .find(|step| step.id.as_str() == id)
            .expect("the headless gate must execute both Rust scripting configurations");
        let mut expected_args = vec![
            "test", "-p", "acacia-script-rs", "--lib", "--test", "plugin", "--test", "data_only",
        ];
        if executor == "parallel" {
            expected_args.extend(["--features", "acacia-ecs/parallel"]);
        }
        expected_args.extend(["--", "--include-ignored"]);
        assert_eq!(script_rs.args, expected_args);
        assert!(script_rs
            .env
            .contains(&("ACACIA_TEST_SCRIPT_EXECUTOR", executor)));
        assert_eq!(
            promoted_suite_targets(script_rs, false),
            vec![
                CargoTestTarget::Lib,
                CargoTestTarget::IntegrationTest("plugin"),
                CargoTestTarget::IntegrationTest("data_only"),
            ]
        );
    }

    let docs = steps
        .iter()
        .find(|step| step.id.as_str() == "fast.script-rs-doc-tests")
        .expect("the headless gate must retain Rust scripting doctests");
    assert_eq!(docs.args, vec!["test", "-p", "acacia-script-rs", "--doc"]);
    assert_eq!(
        promoted_suite_targets(docs, false),
        vec![CargoTestTarget::DocTests("acacia_script_rs")]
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

fn promoted_suite_targets(step: &Step, package_wide: bool) -> Vec<CargoTestTarget> {
    let EvidencePolicy::LibtestTarget(target) = &step.evidence_policy else {
        panic!(
            "{} must qualify on exact libtest evidence",
            step.id.as_str()
        );
    };
    assert_eq!(
        target.selection.package_wide,
        package_wide,
        "{} must qualify the target set its Cargo command actually selects",
        step.id.as_str()
    );
    target
        .required_suites
        .iter()
        .map(|suite| suite.target)
        .collect()
}
