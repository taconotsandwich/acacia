use super::*;

#[test]
fn runtime_determinism_tags_match_typed_metadata_independent_of_order() {
    let scenario_id = "runtime-evidence-001";
    let mut runtime_tags = tags(scenario_id);
    runtime_tags.swap(7, 8);
    let mut accumulator = EvidenceAccumulator::new(
        vec![metadata(scenario_id)],
        fixtures(scenario_id),
        ExecutionClass::Deterministic,
    )
    .unwrap();
    let started = Instant::now();

    accumulator.start_scenario(&runtime_tags, started);
    accumulator.observe_fixture_step(&runtime_tags, "the local fixture project evidence-fixture");
    accumulator.finish_scenario(&runtime_tags, started + Duration::from_millis(1));
    accumulator.run_finished = true;

    let report = accumulator.finish().unwrap();
    assert_eq!(report.scenarios()[0].determinism, determinism());
}

#[test]
fn runtime_determinism_tags_must_exactly_match_validated_typed_metadata() {
    let scenario_id = "runtime-evidence-001";
    let mut runtime_tags = tags(scenario_id);
    runtime_tags[7] = "seed:7".to_owned();
    let mut accumulator = EvidenceAccumulator::new(
        vec![metadata(scenario_id)],
        fixtures(scenario_id),
        ExecutionClass::Deterministic,
    )
    .unwrap();

    accumulator.start_scenario(&runtime_tags, Instant::now());

    assert_eq!(
        accumulator.errors,
        vec![format!(
            "runtime determinism metadata for `{scenario_id}` does not exactly match validated \
             tags [\"randomness:none\", \"timestep:1/60\"]"
        )]
    );
}

#[test]
fn runtime_determinism_tags_require_canonical_typed_values() {
    let scenario_id = "runtime-evidence-001";
    for (index, replacement, expected) in [
        (
            7,
            "seed:07",
            format!(
                "runtime determinism metadata for `{scenario_id}` carries malformed seed tag \
                 `@seed:07`: seed must use canonical decimal encoding"
            ),
        ),
        (
            8,
            "timestep:1/060",
            format!(
                "runtime determinism metadata for `{scenario_id}` carries malformed fixed \
                 timestep tag `@timestep:1/060`: timestep denominator must use canonical decimal \
                 encoding"
            ),
        ),
    ] {
        let mut runtime_tags = tags(scenario_id);
        runtime_tags[index] = replacement.to_owned();
        let mut accumulator = EvidenceAccumulator::new(
            vec![metadata(scenario_id)],
            fixtures(scenario_id),
            ExecutionClass::Deterministic,
        )
        .unwrap();

        accumulator.start_scenario(&runtime_tags, Instant::now());

        assert_eq!(accumulator.errors, vec![expected]);
    }
}

#[test]
fn duplicate_runtime_determinism_tags_are_rejected_exactly() {
    let scenario_id = "runtime-evidence-001";
    for (duplicate, kind) in [
        ("randomness:none", "randomness control"),
        ("timestep:1/60", "fixed timestep"),
    ] {
        let mut runtime_tags = tags(scenario_id);
        runtime_tags.push(duplicate.to_owned());
        let mut accumulator = EvidenceAccumulator::new(
            vec![metadata(scenario_id)],
            fixtures(scenario_id),
            ExecutionClass::Deterministic,
        )
        .unwrap();

        accumulator.start_scenario(&runtime_tags, Instant::now());

        assert_eq!(
            accumulator.errors,
            vec![format!(
                "runtime determinism metadata for `{scenario_id}` carries duplicate {kind} tags"
            )]
        );
    }
}
