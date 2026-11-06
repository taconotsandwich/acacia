use super::*;

fn validate(metadata: &ScenarioMetadata, tags: &[String]) -> Result<(), String> {
    crate::evidence::runtime_metadata::validate_runtime_tags(
        tags,
        metadata.scenario_id.as_str(),
        metadata,
    )
}

#[test]
fn runtime_orthogonal_tags_match_typed_metadata_independent_of_order() {
    let metadata = metadata("runtime-evidence-001");
    let mut runtime_tags = tags(metadata.scenario_id.as_str());
    runtime_tags.swap(6, 7);
    assert!(validate(&metadata, &runtime_tags).is_ok());
}

#[test]
fn every_runtime_execution_dimension_must_match_exactly() {
    let metadata = metadata("runtime-evidence-001");
    for (index, replacement, expected) in [
        (5, "automation:manual", "automation"),
        (6, "seed:7", "randomness"),
        (7, "clock:wall", "clock"),
        (8, "environment:gpu", "environment"),
    ] {
        let mut runtime_tags = tags(metadata.scenario_id.as_str());
        runtime_tags[index] = replacement.to_owned();
        let error = validate(&metadata, &runtime_tags).unwrap_err();
        assert!(error.contains(expected), "expected {expected}, got {error}");
    }
}

#[test]
fn duplicate_unknown_and_legacy_runtime_tags_are_rejected() {
    let metadata = metadata("runtime-evidence-001");
    for extra in [
        "randomness:none",
        "timestep:1/60",
        "adapter:future",
        "capability:future",
        "deterministic",
    ] {
        let mut runtime_tags = tags(metadata.scenario_id.as_str());
        runtime_tags.push(extra.to_owned());
        assert!(
            validate(&metadata, &runtime_tags).is_err(),
            "runtime tag `{extra}` was not rejected"
        );
    }
}

#[test]
fn optional_platform_target_is_absent_exactly() {
    let metadata = metadata("runtime-evidence-001");
    let mut runtime_tags = tags(metadata.scenario_id.as_str());
    runtime_tags.push("target:windows".to_owned());
    assert!(
        validate(&metadata, &runtime_tags)
            .unwrap_err()
            .contains("platform target")
    );
}
