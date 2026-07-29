use std::path::PathBuf;

use cucumber::gherkin::{Feature, GherkinEnv};

use super::*;

const VALID_TAGS: &str = "@scenario:runtime-play-smoke-001 \
    @requirement:runtime.play-mode.snapshot \
    @criticality:required \
    @oracle:state-transition \
    @independence:independently-derived \
    @environment:headless \
    @deterministic \
    @randomness:none \
    @timestep:1/60";
const VALID_STEPS: &str =
    "    Given an immutable setup\n    When one product action occurs\n    Then a public result is observed";

fn parse(tags: &str, steps: &str) -> Feature {
    let mut feature = Feature::parse(
        format!("Feature: Schema fixture\n\n  {tags}\n  Scenario: Schema scenario\n{steps}\n"),
        GherkinEnv::default(),
    )
    .expect("synthetic schema feature must parse");
    feature.path = Some(PathBuf::from("schema-fixture.feature"));
    feature
}

fn without_tag(tag: &str) -> FeatureContractError {
    let tags = VALID_TAGS
        .split_whitespace()
        .filter(|candidate| *candidate != tag)
        .collect::<Vec<_>>()
        .join(" ");
    validate_feature_schema(&[parse(&tags, VALID_STEPS)])
        .expect_err("the removed required tag must be rejected")
}

#[test]
fn scenario_without_requirement_tag_is_rejected() {
    let error = without_tag("@requirement:runtime.play-mode.snapshot");
    assert!(error
        .violations()
        .iter()
        .any(|violation| violation.contains("missing requirement ID tag")));
}

#[test]
fn unknown_requirement_tag_is_rejected() {
    let tags = VALID_TAGS.replace(
        "@requirement:runtime.play-mode.snapshot",
        "@requirement:runtime.play-mode.invented",
    );
    let error = validate_feature_metadata(&[parse(&tags, VALID_STEPS)])
        .expect_err("a syntactically valid unknown requirement must fail");
    assert!(
        error
            .violations()
            .iter()
            .any(|violation| violation
                .contains("unknown requirement ID `runtime.play-mode.invented`"))
    );
}

#[test]
fn known_but_mismatched_requirement_tag_is_rejected() {
    let tags = VALID_TAGS.replace(
        "@requirement:runtime.play-mode.snapshot",
        "@requirement:runtime.physics.deterministic-gravity",
    );
    let error = validate_feature_metadata(&[parse(&tags, VALID_STEPS)])
        .expect_err("a known requirement owned by another scenario must fail");
    assert!(error.violations().iter().any(|violation| {
        violation.contains(
            "catalog-bound to requirement `runtime.play-mode.snapshot`, not \
             `runtime.physics.deterministic-gravity`",
        )
    }));
}

#[test]
fn duplicate_scenario_id_is_rejected() {
    let first = parse(VALID_TAGS, VALID_STEPS);
    let mut second = parse(VALID_TAGS, VALID_STEPS);
    second.path = Some(PathBuf::from("second-schema-fixture.feature"));
    let error = validate_feature_schema(&[first, second])
        .expect_err("scenario IDs must be globally unique");
    assert!(error
        .violations()
        .iter()
        .any(|violation| violation.contains("duplicate scenario ID")));
}

#[test]
fn duplicate_and_malformed_metadata_is_rejected() {
    let duplicate_fields = [
        "@scenario:runtime-smoke-002",
        "@requirement:runtime.play-mode.second-snapshot",
        "@criticality:advisory",
        "@oracle:property",
        "@independence:implementation-coupled",
        "@environment:editor",
    ];
    for duplicate in duplicate_fields {
        let tags = format!("{VALID_TAGS} {duplicate}");
        let error = validate_feature_metadata(&[parse(&tags, "    Then a registered outcome")])
            .expect_err("duplicate fields must fail");
        assert!(
            error.to_string().contains("duplicate"),
            "unexpected duplicate-field error for {duplicate}: {error}"
        );
    }

    let malformed = [
        "@scenario:Runtime_Smoke",
        "@requirement:runtime",
        "@criticality:mandatory",
        "@oracle:self-confirming",
        "@independence:self-confirming",
        "@environment:anywhere",
        "@deterministic",
    ]
    .join(" ");
    let error = validate_feature_metadata(&[parse(&malformed, "    Then a registered outcome")])
        .expect_err("malformed values must fail");
    let display = error.to_string();
    assert!(display.contains(
        "Gherkin scenario ID `Runtime_Smoke` must be lowercase kebab-case with a numeric ordinal \
         suffix"
    ));
    assert!(display.contains("malformed requirement ID"));
    assert!(display.contains("unknown requirement criticality"));
    assert!(display.contains("unknown oracle class"));
    assert!(display.contains("unknown oracle independence"));
    assert!(display.contains("unknown acceptance environment"));
}

#[test]
fn scenario_without_criticality_tag_is_rejected() {
    let error = without_tag("@criticality:required");
    assert!(error
        .violations()
        .iter()
        .any(|violation| violation.contains("missing requirement criticality tag")));
}

#[test]
fn scenario_without_oracle_tag_is_rejected() {
    let error = without_tag("@oracle:state-transition");
    assert!(error
        .violations()
        .iter()
        .any(|violation| violation.contains("missing oracle class tag")));
}

#[test]
fn scenario_without_oracle_independence_tag_is_rejected() {
    let error = without_tag("@independence:independently-derived");
    assert!(error
        .violations()
        .iter()
        .any(|violation| violation.contains("missing oracle independence tag")));
}

#[test]
fn scenario_without_environment_tag_is_rejected() {
    let error = without_tag("@environment:headless");
    assert!(error
        .violations()
        .iter()
        .any(|violation| violation.contains("missing environment tag")));
}

#[test]
fn scenario_without_execution_class_is_rejected() {
    let error = without_tag("@deterministic");
    assert!(error
        .violations()
        .iter()
        .any(|violation| violation.contains("missing execution class")));
}

#[test]
fn deterministic_scenario_without_seed_or_timestep_is_rejected() {
    let tags = VALID_TAGS.replace(" @timestep:1/60", "");
    let error = validate_feature_schema(&[parse(&tags, VALID_STEPS)])
        .expect_err("randomness:none alone is not a deterministic control");
    assert!(error.violations().iter().any(|violation| {
        violation.contains("deterministic scenario requires `@seed:<u64>` and/or")
    }));
}

#[test]
fn deterministic_seed_or_timestep_controls_are_typed() {
    let seed_only = VALID_TAGS
        .replace("@randomness:none", "@seed:7")
        .replace(" @timestep:1/60", "");
    let seed = validate_feature_schema(&[parse(&seed_only, VALID_STEPS)]).unwrap();
    assert_eq!(
        seed[0].determinism.randomness,
        Some(RandomnessControl::Seed(7))
    );
    assert_eq!(seed[0].determinism.fixed_timestep, None);

    let timestep_only = VALID_TAGS.replace(" @randomness:none", "");
    let timestep = validate_feature_schema(&[parse(&timestep_only, VALID_STEPS)]).unwrap();
    assert_eq!(timestep[0].determinism.randomness, None);
    assert_eq!(
        timestep[0]
            .determinism
            .fixed_timestep
            .expect("fixed timestep is present")
            .to_string(),
        "1/60"
    );
}

#[test]
fn duplicate_deterministic_control_tags_are_rejected() {
    let cases = [
        (
            format!("{VALID_TAGS} @randomness:none"),
            "duplicate randomness control tags",
        ),
        (
            format!(
                "{} @seed:7",
                VALID_TAGS.replace("@randomness:none", "@seed:7")
            ),
            "duplicate seed tags",
        ),
        (
            format!("{VALID_TAGS} @timestep:1/60"),
            "duplicate fixed timestep tags",
        ),
    ];
    for (tags, expected) in cases {
        let error = validate_feature_schema(&[parse(&tags, VALID_STEPS)])
            .expect_err("duplicate deterministic controls must fail closed");
        assert!(
            error
                .violations()
                .iter()
                .any(|violation| violation.contains(expected)),
            "missing `{expected}` in {error}"
        );
    }
}

#[test]
fn deterministic_timestep_rejects_zero_denominator_and_non_reduced_rational() {
    let cases = [
        ("1/0", "numerator and denominator must both be nonzero"),
        ("2/120", "rational must be reduced to canonical form"),
    ];
    for (timestep, expected) in cases {
        let tags = VALID_TAGS.replace("@timestep:1/60", &format!("@timestep:{timestep}"));
        let error = validate_feature_schema(&[parse(&tags, VALID_STEPS)])
            .expect_err("zero-denominator and non-reduced timesteps must fail closed");
        assert!(
            error
                .violations()
                .iter()
                .any(|violation| violation.contains(expected)),
            "missing `{expected}` for {timestep} in {error}"
        );
    }
}

#[test]
fn deterministic_scenario_with_noncanonical_seed_is_rejected() {
    let tags = VALID_TAGS
        .replace("@randomness:none", "@seed:07")
        .replace(" @timestep:1/60", "");
    let error = validate_feature_schema(&[parse(&tags, VALID_STEPS)])
        .expect_err("a seed with a leading zero must fail closed");
    assert!(error
        .violations()
        .iter()
        .any(|violation| violation.contains("seed must use canonical decimal encoding")));
}

#[test]
fn deterministic_scenario_with_malformed_timestep_is_rejected() {
    for malformed in ["0/60", "01/60", "0.0166667"] {
        let tags = VALID_TAGS.replace("@timestep:1/60", &format!("@timestep:{malformed}"));
        let error = validate_feature_schema(&[parse(&tags, VALID_STEPS)])
            .expect_err("noncanonical fixed timestep must fail");
        assert!(
            error
                .violations()
                .iter()
                .any(|violation| violation.contains("malformed fixed timestep")),
            "unexpected error for {malformed}: {error}"
        );
    }
}

#[test]
fn deterministic_scenario_with_conflicting_randomness_controls_is_rejected() {
    let tags = format!("{VALID_TAGS} @seed:7");
    let error = validate_feature_schema(&[parse(&tags, VALID_STEPS)])
        .expect_err("randomness:none and a seed cannot both govern one scenario");
    assert!(error
        .violations()
        .iter()
        .any(|violation| violation.contains("are mutually exclusive")));
}

#[test]
fn scenario_outline_requires_unique_case_ids() {
    let cases = [
        (
            "    Examples:\n      | value |\n      | first |\n",
            "exactly one `case_id` column",
        ),
        (
            "    Examples:\n      | case_id | value |\n      |         | first |\n",
            "malformed Scenario Outline case_id",
        ),
        (
            "    Examples:\n      | case_id | value |\n      | repeated | first |\n      | repeated | second |\n",
            "duplicate Scenario Outline case_id `repeated`",
        ),
        (
            "    Examples: first\n      | case_id | value |\n      | repeated | first |\n\n    \
             Examples: second\n      | case_id | value |\n      | repeated | second |\n",
            "duplicate Scenario Outline case_id `repeated`",
        ),
    ];
    for (examples, expected) in cases {
        let mut feature = Feature::parse(
            format!(
                "Feature: Outline schema\n\n  {VALID_TAGS}\n  Scenario Outline: Cases\n    \
                 Given an immutable setup\n    When <value> occurs\n    Then a result is observed\n\n\
                 {examples}"
            ),
            GherkinEnv::default(),
        )
        .unwrap();
        feature.path = Some(PathBuf::from("outline-schema.feature"));
        let error = validate_feature_schema(&[feature])
            .expect_err("invalid outline case identity must fail closed");
        assert!(
            error
                .violations()
                .iter()
                .any(|violation| violation.contains(expected)),
            "missing `{expected}` in {error}"
        );
    }
}

#[test]
fn scenario_outline_with_unique_case_ids_remains_execution_unsupported() {
    let mut feature = Feature::parse(
        format!(
            "Feature: Outline schema\n\n  {VALID_TAGS}\n  Scenario Outline: Cases\n    \
             Given an immutable setup\n    When <value> occurs\n    Then a result is observed\n\n    \
             Examples:\n      | case_id | value |\n      | first-case | first |\n      | second-case | second |\n"
        ),
        GherkinEnv::default(),
    )
    .unwrap();
    feature.path = Some(PathBuf::from("outline-schema.feature"));
    let error = validate_feature_schema(&[feature])
        .expect_err("row-level evidence identity is not implemented in C2");
    assert!(error
        .violations()
        .iter()
        .any(|violation| violation.contains("execution-unsupported")));
    assert!(!error.violations().iter().any(|violation| violation
        .contains("malformed Scenario Outline case_id")
        || violation.contains("duplicate Scenario Outline case_id")
        || violation.contains("exactly one `case_id` column")));
}

#[test]
fn scenario_without_then_is_rejected() {
    let feature = parse(
        VALID_TAGS,
        "    Given an immutable setup\n    When one product action occurs",
    );
    let error =
        validate_feature_schema(&[feature]).expect_err("a scenario without a Then must fail");
    assert!(error
        .violations()
        .iter()
        .any(|violation| violation.contains("no Then assertion")));
}

#[test]
fn scenario_id_requires_numeric_ordinal_suffix() {
    let tags = VALID_TAGS.replace(
        "@scenario:runtime-play-smoke-001",
        "@scenario:runtime-play-smoke",
    );
    let error = validate_feature_schema(&[parse(&tags, VALID_STEPS)])
        .expect_err("formal Gherkin IDs require a numeric ordinal");
    assert!(error.violations().iter().any(|violation| {
        violation.contains("must be lowercase kebab-case with a numeric ordinal suffix")
    }));
}
