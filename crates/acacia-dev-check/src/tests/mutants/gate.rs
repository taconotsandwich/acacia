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

#[test]
fn environment_merge_keeps_fixture_values_and_refuses_conflicts() {
    let first = PlanStep {
        id: "breadth.game".to_string(),
        env: BTreeMap::from([
            ("ACACIA_FIXTURE".to_string(), "/fixtures/worker".to_string()),
            ("CARGO_TARGET_DIR".to_string(), "/baseline/target".to_string()),
        ]),
    };
    let same = PlanStep {
        id: "breadth.tests".to_string(),
        env: BTreeMap::from([("ACACIA_FIXTURE".to_string(), "/fixtures/worker".to_string())]),
    };
    assert_eq!(
        merge_environment(&[first.clone(), same]).unwrap(),
        BTreeMap::from([("ACACIA_FIXTURE".to_string(), "/fixtures/worker".to_string())])
    );
    let conflicting = PlanStep {
        id: "breadth.other-tests".to_string(),
        env: BTreeMap::from([("ACACIA_FIXTURE".to_string(), "/fixtures/other".to_string())]),
    };
    let error = merge_environment(&[first, conflicting]).unwrap_err();
    assert!(error.contains("breadth.game"));
    assert!(error.contains("breadth.other-tests"));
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
        total_mutants: 10,
        caught: 7,
        missed: 1,
        timeout: 2,
        unviable: 3,
    };
    assert_eq!(
        summary_line(&outcomes, Path::new("target/mutants/game/mutants.out/missed.txt")).unwrap(),
        "==> Mutation outcomes: 7 caught, 1 missed, 2 timeout, 3 unviable, score 70.00%; \
         target/mutants/game/mutants.out/missed.txt"
    );
}
