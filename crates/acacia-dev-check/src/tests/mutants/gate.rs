use super::*;

fn gate() -> Gate {
    Gate::from_plan(
        parse_plan(
            br#"{
                "steps": [{"id": "breadth.ready", "env": {}}],
                "left_out": [{"id": "breadth.windows-only", "missing_hosts": ["windows"]}]
            }"#,
        )
        .unwrap(),
        vec!["host".to_string()],
        vec!["web".to_string()],
    )
}

#[test]
fn plan_gate_distinguishes_in_left_out_and_missing_breadth_steps() {
    assert_eq!(gate().package("ready"), PackageGate::In);
    assert_eq!(
        gate().package("windows-only"),
        PackageGate::LeftOut(vec!["windows".to_string()])
    );
    assert_eq!(gate().package("absent"), PackageGate::Missing);
}

fn variant_gate() -> Gate {
    Gate::from_plan(
        parse_plan(
            br#"{
                "steps": [
                    {"id": "breadth.audio.device", "env": {}},
                    {"id": "breadth.audio.full", "env": {}},
                    {"id": "breadth.audio-io", "env": {}},
                    {"id": "breadth.mixed.full", "env": {}},
                    {"id": "breadth.helper", "env": {}}
                ],
                "left_out": [
                    {"id": "breadth.mixed.apple", "missing_hosts": ["macos"]},
                    {"id": "breadth.devices.android", "missing_hosts": ["android"]},
                    {"id": "breadth.devices.apple", "missing_hosts": ["macos", "ios"]}
                ]
            }"#,
        )
        .unwrap(),
        vec!["host".to_string()],
        vec!["web".to_string()],
    )
}

#[test]
fn variant_only_packages_are_in_through_their_variant_steps() {
    let gate = variant_gate();
    assert_eq!(gate.package("audio"), PackageGate::In);
    assert_eq!(
        gate.package_steps("audio", &[]),
        ["breadth.audio.device", "breadth.audio.full"]
    );
}

#[test]
fn package_steps_never_take_a_longer_package_name() {
    let gate = variant_gate();
    assert_eq!(gate.package_steps("audio-io", &[]), ["breadth.audio-io"]);
    assert_eq!(gate.package("aud"), PackageGate::Missing);
    assert_eq!(gate.package_steps("aud", &[]), Vec::<String>::new());
}

#[test]
fn partly_left_out_packages_run_their_host_steps() {
    let gate = variant_gate();
    assert_eq!(gate.package("mixed"), PackageGate::In);
    assert_eq!(gate.package_steps("mixed", &[]), ["breadth.mixed.full"]);
}

#[test]
fn wholly_left_out_variants_name_every_missing_host() {
    assert_eq!(
        variant_gate().package("devices"),
        PackageGate::LeftOut(vec!["android".to_string(), "ios".to_string(), "macos".to_string()])
    );
}

#[test]
fn package_steps_add_each_test_package_once() {
    let test_packages = ["helper".to_string(), "audio".to_string()];
    assert_eq!(
        variant_gate().package_steps("audio", &test_packages),
        ["breadth.audio.device", "breadth.audio.full", "breadth.helper"]
    );
}

#[test]
fn environment_merge_keeps_fixture_values_and_refuses_conflicts() {
    let first = PlanStep {
        id: "breadth.game".to_string(),
        env: BTreeMap::from([
            ("ACACIA_FIXTURE".to_string(), "/fixtures/worker".to_string()),
            ("CARGO_TARGET_DIR".to_string(), "/baseline/target".to_string()),
        ]),
        command: None,
    };
    let same = PlanStep {
        id: "breadth.tests".to_string(),
        env: BTreeMap::from([("ACACIA_FIXTURE".to_string(), "/fixtures/worker".to_string())]),
        command: None,
    };
    assert_eq!(
        merge_environment(&[first.clone(), same]).unwrap(),
        BTreeMap::from([("ACACIA_FIXTURE".to_string(), "/fixtures/worker".to_string())])
    );
    let conflicting = PlanStep {
        id: "breadth.other-tests".to_string(),
        env: BTreeMap::from([("ACACIA_FIXTURE".to_string(), "/fixtures/other".to_string())]),
        command: None,
    };
    let error = merge_environment(&[first, conflicting]).unwrap_err();
    assert!(error.contains("breadth.game"));
    assert!(error.contains("breadth.other-tests"));
}

#[test]
fn a_package_is_built_with_what_each_of_its_breadth_steps_turns_on() {
    let gate = Gate::from_plan(
        parse_plan(
            br#"{
                "steps": [
                    {"id": "breadth.audio.device", "command": ["cargo", "test", "-p", "audio"]},
                    {"id": "breadth.audio.full", "command": ["cargo", "test", "-p", "audio", "--all-features"]},
                    {"id": "breadth.audio-io", "command": ["cargo", "test", "-p", "audio-io", "--features", "wav"]},
                    {"id": "breadth.recipe", "command": null}
                ],
                "left_out": []
            }"#,
        )
        .unwrap(),
        vec!["host".to_string()],
        vec!["web".to_string()],
    );
    let steps = gate.step_features("audio");
    assert_eq!(steps.len(), 2);
    assert!(!steps[0].all && steps[1].all, "{steps:?}");
    assert_eq!(gate.step_features("audio-io")[0].listed, ["wav"]);
    assert!(gate.step_features("absent").is_empty());
    // A step that runs a recipe has no cargo command: it builds the default
    // features.
    assert_eq!(
        gate.step_features("recipe"),
        [step_features(&[])],
        "a recipe step keeps the defaults"
    );
}

#[test]
fn package_output_uses_the_shard_name() {
    let root = Path::new("/workspace");
    assert_eq!(
        package_output(root, "acacia-audio-io", None).unwrap(),
        PathBuf::from("/workspace/target/mutants/acacia-audio-io")
    );
    assert_eq!(
        package_output(root, "acacia-audio-io", Some("0/8")).unwrap(),
        PathBuf::from("/workspace/target/mutants/acacia-audio-io-0-of-8")
    );
}

#[test]
fn mutation_timeout_is_at_least_two_minutes_and_five_baselines() {
    assert_eq!(timeout(Duration::from_secs(1)), 120);
    assert_eq!(timeout(Duration::from_secs(31)), 155);
}

#[test]
fn summary_names_all_outcomes_and_missed_report() {
    let outcomes = MutationOutcomes {
        total_mutants: 13,
        caught: 6,
        missed: 2,
        timeout: 2,
        unviable: 3,
    };
    // A timed-out mutant counts as caught, and is still named on its own.
    assert_eq!(
        summary_line(&outcomes, Path::new("target/mutants/game/mutants.out/missed.txt")).unwrap(),
        "==> Mutation outcomes: 6 caught, 2 missed, 2 timeout, 3 unviable, score 80.00%; \
         target/mutants/game/mutants.out/missed.txt"
    );
}

#[test]
fn the_score_counts_a_timed_out_mutant_as_caught() {
    let outcomes = |caught, missed, timeout| MutationOutcomes {
        total_mutants: caught + missed + timeout,
        caught,
        missed,
        timeout,
        unviable: 0,
    };
    assert_eq!(score(&outcomes(0, 0, 2)).unwrap(), 100.0);
    assert_eq!(score(&outcomes(1, 2, 1)).unwrap(), 50.0);
    assert_eq!(score(&outcomes(0, 1, 0)).unwrap(), 0.0);
    assert_eq!(score_parts(&outcomes(3, 1, 2)).unwrap(), (5, 6));
    assert!(
        score(&outcomes(0, 0, 0))
            .unwrap_err()
            .contains("zero mutants were tested")
    );
}
