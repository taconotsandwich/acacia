use super::*;

fn accumulator(scenario_id: &str) -> EvidenceAccumulator {
    accumulator_for(
        vec![metadata(scenario_id)],
        fixtures(scenario_id),
        target(AcceptanceEnvironment::Headless),
    )
    .unwrap()
}

#[test]
fn runtime_orthogonal_tags_match_typed_metadata_independent_of_order() {
    let scenario_id = "runtime-evidence-001";
    let mut runtime_tags = tags(scenario_id);
    runtime_tags.swap(6, 7);
    runtime_tags.swap(8, 9);
    let mut accumulator = accumulator(scenario_id);
    let started = Instant::now();

    let execution_id = execution_id(scenario_id);
    accumulator.start_scenario(execution_id.clone(), &runtime_tags, started);
    accumulator.observe_fixture_step(&execution_id, "the local fixture project evidence-fixture");
    record_successful_teardown(&mut accumulator, scenario_id);
    accumulator.finish_scenario(&execution_id, started + Duration::from_millis(1));
    accumulator.run_finished = true;

    let report = accumulator.finish().unwrap();
    assert_eq!(report.scenarios()[0].clock, clock());
    assert_eq!(report.scenarios()[0].randomness, RandomnessControl::None);
}

#[test]
fn every_runtime_execution_dimension_must_match_exactly() {
    let scenario_id = "runtime-evidence-001";
    for (index, replacement, expected) in [
        (5, "automation:manual", "automation"),
        (6, "seed:7", "randomness"),
        (7, "clock:wall", "clock"),
        (8, "environment:gpu", "environment"),
        (9, "adapter:loopback", "adapter"),
    ] {
        let mut runtime_tags = tags(scenario_id);
        runtime_tags[index] = replacement.to_owned();
        let mut accumulator = accumulator(scenario_id);
        accumulator.start_scenario(execution_id(scenario_id), &runtime_tags, Instant::now());
        assert!(
            accumulator.errors[0].contains(expected),
            "expected {expected} error, got {:?}",
            accumulator.errors
        );
    }
}

#[test]
fn duplicate_unknown_and_legacy_runtime_tags_are_rejected() {
    let scenario_id = "runtime-evidence-001";
    for extra in [
        "randomness:none",
        "timestep:1/60",
        "adapter:runtime-play",
        "adapter:future",
        "capability:future",
        "deterministic",
    ] {
        let mut runtime_tags = tags(scenario_id);
        runtime_tags.push(extra.to_owned());
        let mut accumulator = accumulator(scenario_id);
        accumulator.start_scenario(execution_id(scenario_id), &runtime_tags, Instant::now());
        assert!(
            !accumulator.errors.is_empty(),
            "runtime tag `{extra}` was not rejected"
        );
    }
}

#[test]
fn optional_platform_target_is_absent_exactly() {
    let scenario_id = "runtime-evidence-001";
    let mut runtime_tags = tags(scenario_id);
    runtime_tags.push("target:windows".to_owned());
    let mut accumulator = accumulator(scenario_id);
    accumulator.start_scenario(execution_id(scenario_id), &runtime_tags, Instant::now());
    assert!(accumulator.errors[0].contains("platform target"));
}
