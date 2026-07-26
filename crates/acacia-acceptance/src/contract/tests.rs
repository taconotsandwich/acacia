use acacia_validation::{OracleIndependence, RequirementCriticality};
use cucumber::{
    gherkin::{Feature, GherkinEnv},
    given, then, World,
};

use super::*;

const VALID_TAGS: &str = "@scenario:runtime-smoke-001 \
    @requirement:runtime.play-mode.snapshot \
    @criticality:required \
    @oracle:state-transition \
    @independence:independently-derived \
    @environment:headless \
    @deterministic";

#[derive(Debug, Default, World)]
struct RegistryWorld;

#[given(regex = "^a .* step$")]
fn broad_step(_: &mut RegistryWorld) {}

#[given("a registered step")]
fn exact_step(_: &mut RegistryWorld) {}

#[then("observed")]
fn observed(_: &mut RegistryWorld) {}

fn parse(tags: &str, steps: &str) -> Feature {
    let mut feature = Feature::parse(
        format!("Feature: Contract fixture\n\n  {tags}\n  Scenario: Contract scenario\n{steps}\n"),
        GherkinEnv::default(),
    )
    .expect("synthetic feature must parse");
    feature.path = Some(PathBuf::from("contract-fixture.feature"));
    feature
}

fn valid_feature() -> Feature {
    parse(
        VALID_TAGS,
        "    Given a registered step\n    Then an outcome",
    )
}

#[test]
fn valid_metadata_is_typed() {
    let metadata = validate_feature_metadata(&[valid_feature()])
        .expect("complete qualified metadata must pass");
    assert_eq!(metadata.len(), 1);
    assert_eq!(
        metadata[0].source_path,
        PathBuf::from("contract-fixture.feature")
    );
    assert_eq!(metadata[0].source_line, 4);
    assert_eq!(metadata[0].scenario_id, "runtime-smoke-001");
    assert_eq!(
        metadata[0].requirement_id,
        RequirementId::parse("runtime.play-mode.snapshot").unwrap()
    );
    assert_eq!(metadata[0].criticality, RequirementCriticality::Required);
    assert_eq!(metadata[0].oracle_class, OracleClass::StateTransition);
    assert_eq!(
        metadata[0].oracle_independence,
        OracleIndependence::IndependentlyDerived
    );
    assert_eq!(metadata[0].environment, AcceptanceEnvironment::Headless);
    assert_eq!(metadata[0].execution_class, ExecutionClass::Deterministic);
}

#[test]
fn each_metadata_field_is_required() {
    let fields = [
        "@scenario:runtime-smoke-001",
        "@requirement:runtime.play-mode.snapshot",
        "@criticality:required",
        "@oracle:state-transition",
        "@independence:independently-derived",
        "@environment:headless",
    ];
    for missing in fields {
        let tags = format!(
            "{} @deterministic",
            fields
                .into_iter()
                .filter(|field| *field != missing)
                .collect::<Vec<_>>()
                .join(" ")
        );
        let error = validate_feature_metadata(&[parse(&tags, "    Then a registered outcome")])
            .expect_err("a missing metadata field must fail");
        assert!(
            error.to_string().contains("missing"),
            "unexpected error for {missing}: {error}"
        );
    }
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
    assert!(display.contains("malformed scenario ID"));
    assert!(display.contains("malformed requirement ID"));
    assert!(display.contains("unknown requirement criticality"));
    assert!(display.contains("unknown oracle class"));
    assert!(display.contains("unknown oracle independence"));
    assert!(display.contains("unknown acceptance environment"));
}

#[test]
fn execution_class_is_required_and_mutually_exclusive() {
    let without_execution = VALID_TAGS.replace(" @deterministic", "");
    let error =
        validate_feature_metadata(&[parse(&without_execution, "    Then a registered outcome")])
            .expect_err("an execution class is required");
    assert!(error.to_string().contains("missing execution class"));

    for (tag, expected) in EXECUTION_TAGS {
        let tags = format!("{without_execution} @{tag}");
        let metadata = validate_feature_metadata(&[parse(&tags, "    Then a registered outcome")])
            .expect("each canonical execution class must be accepted");
        assert_eq!(metadata[0].execution_class, expected);
    }

    for conflicting in ["@gpu", "@deterministic"] {
        let tags = format!("{VALID_TAGS} {conflicting}");
        let error = validate_feature_metadata(&[parse(&tags, "    Then a registered outcome")])
            .expect_err("duplicate or conflicting execution classes must fail");
        assert!(error
            .to_string()
            .contains("duplicate or conflicting execution classes"));
    }
}

#[test]
fn duplicate_scenario_ids_across_features_are_rejected() {
    let first = valid_feature();
    let mut second = valid_feature();
    second.name = "Second feature".to_owned();
    let error = validate_feature_metadata(&[first, second])
        .expect_err("scenario IDs must be globally unique");
    assert!(error.to_string().contains("duplicate scenario ID"));
}

#[test]
fn allow_skipped_is_forbidden_at_feature_and_scenario_scope() {
    let mut feature = valid_feature();
    feature.tags.push("allow-skipped".to_owned());
    feature.scenarios[0]
        .tags
        .push("ALLOW_SKIPPED:reason".to_owned());
    let error =
        validate_feature_metadata(&[feature]).expect_err("skip escapes must fail everywhere");
    let display = error.to_string();
    assert!(display.contains("@allow-skipped"));
    assert!(display.contains("@ALLOW_SKIPPED:reason"));
}

#[test]
fn allow_skipped_is_forbidden_at_rule_and_examples_scope() {
    let mut rule = Feature::parse(
        format!(
            "Feature: Rule fixture\n\n  @allow.skipped.because\n  Rule: Qualified rule\n\n    \
             {VALID_TAGS}\n    Scenario: Contract scenario\n      Then an outcome\n"
        ),
        GherkinEnv::default(),
    )
    .expect("synthetic rule must parse");
    rule.path = Some(PathBuf::from("rule-fixture.feature"));
    let error = validate_feature_metadata(&[rule]).expect_err("rule skip escape must fail");
    assert!(error.to_string().contains("@allow.skipped.because"));

    let mut examples = Feature::parse(
        format!(
            "Feature: Outline fixture\n\n  {VALID_TAGS}\n  Scenario Outline: Contract scenario\n    \
             Then <outcome>\n\n    @allow_skipped\n    Examples:\n      | outcome |\n      | observed |\n"
        ),
        GherkinEnv::default(),
    )
    .expect("synthetic outline must parse");
    examples.path = Some(PathBuf::from("outline-fixture.feature"));
    let error = validate_feature_metadata(&[examples]).expect_err("examples skip escape must fail");
    assert!(error.to_string().contains("@allow_skipped"));
}

#[test]
fn metadata_must_be_local_to_each_scenario() {
    let mut feature = valid_feature();
    feature.tags = feature.scenarios[0].tags.clone();
    feature.scenarios[0].tags.clear();
    let error = validate_feature_metadata(&[feature])
        .expect_err("inherited metadata is not scenario-local");
    let display = error.to_string();
    assert!(display.contains("must be declared on each scenario"));
    assert!(display.contains("missing scenario ID"));
    assert!(display.contains("execution class must be declared on each scenario"));
    assert!(display.contains("missing execution class"));
}

#[test]
fn scenarios_require_executable_assertions() {
    let no_steps = parse(VALID_TAGS, "");
    let no_then = parse(VALID_TAGS, "    Given a registered step");
    let error = validate_feature_metadata(&[no_steps, no_then])
        .expect_err("empty and assertion-free scenarios must fail");
    let display = error.to_string();
    assert!(display.contains("no executable steps"));
    assert!(display.contains("no Then assertion"));
}

#[test]
fn undefined_and_ambiguous_steps_are_rejected_before_execution() {
    let feature = parse(
        VALID_TAGS,
        "    Given an undefined step\n    And a registered step\n    Then an outcome",
    );
    let error = validate_step_definitions(&[feature], &RegistryWorld::collection())
        .expect_err("zero or multiple registry matches must fail");
    let display = error.to_string();
    assert!(display.contains("undefined Given step `an undefined step`"));
    assert!(display.contains("ambiguous Given step `a registered step`"));
    assert!(display.contains("undefined Then step `an outcome`"));
}

#[test]
fn scenario_outlines_are_matched_after_examples_expansion() {
    let feature = Feature::parse(
        format!(
            "Feature: Outline fixture\n\n  {VALID_TAGS}\n  Scenario Outline: Contract scenario\n    \
             Then <outcome>\n\n    Examples:\n      | outcome |\n      | observed |\n"
        ),
        GherkinEnv::default(),
    )
    .expect("synthetic outline must parse");
    validate_step_definitions(&[feature], &RegistryWorld::collection())
        .expect("expanded example value must match the registered step");
}

#[test]
fn an_empty_suite_is_not_a_passing_suite() {
    let error =
        validate_feature_metadata(&[]).expect_err("zero scenarios must not pass validation");
    assert!(error.to_string().contains("contains no scenarios"));
}

#[test]
fn in_memory_scenarios_cannot_claim_file_provenance() {
    let mut feature = valid_feature();
    feature.path = None;

    let error = validate_feature_metadata(&[feature])
        .expect_err("a scenario without a parsed source path must fail");

    assert!(error.to_string().contains("source path is unavailable"));
}
