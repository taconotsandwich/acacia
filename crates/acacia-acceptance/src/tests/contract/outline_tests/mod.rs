use std::path::PathBuf;

use cucumber::gherkin::{Feature, GherkinEnv};

use super::*;

const TAGS: &str = "@scenario:runtime-outline-001 \
    @requirement:runtime.outline.identity \
    @criticality:required \
    @oracle:state-transition \
    @independence:independently-derived \
    @automation:automated \
    @timestep:1/60 \
    @randomness:none \
    @environment:headless \
    @adapter:runtime-play";

fn ordinary_feature() -> Feature {
    let mut feature = Feature::parse(
        format!(
            "Feature: Outline\n\n  {TAGS}\n  Scenario: Contract scenario\n    Given a setup\n    \
             When an action\n    Then observed\n"
        ),
        GherkinEnv::default(),
    )
    .unwrap();
    feature.path = Some(PathBuf::from("outline.feature"));
    feature
}

#[test]
fn outlines_bind_every_reviewed_case_to_an_exact_execution_identity() {
    let mut feature = Feature::parse(
        format!(
            "Feature: Outline\n\n  {TAGS}\n  Scenario Outline: Contract scenario\n    \
             Given a setup step\n    When <action>\n    Then observed\n\n    Examples:\n      \
             | case_id | action |\n      | first-case | an action |\n      \
             | second-case | an action |\n"
        ),
        GherkinEnv::default(),
    )
    .unwrap();
    feature.path = Some(PathBuf::from("outline.feature"));
    let metadata = validate_feature_schema(&[feature]).unwrap();
    let scenario = &metadata[0];
    assert_eq!(
        scenario
            .cases
            .iter()
            .map(|case| (case.case_id().as_str(), case.row_ordinal()))
            .collect::<Vec<_>>(),
        [("first-case", 1), ("second-case", 2)]
    );
    assert_eq!(
        scenario
            .execution_ids()
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        [
            "runtime-outline-001[first-case]",
            "runtime-outline-001[second-case]"
        ]
    );
    let partition = ExecutionPartition::from_metadata(
        &metadata,
        ExecutionTarget::new(AutomationMode::Automated, AcceptanceEnvironment::Headless),
    )
    .unwrap();
    assert_eq!(
        partition
            .execution_ids()
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        [
            "runtime-outline-001[first-case]",
            "runtime-outline-001[second-case]"
        ]
    );
}

#[test]
fn execution_partition_rejects_duplicate_case_inventory_even_after_schema_review() {
    let mut metadata = validate_feature_schema(&[ordinary_feature()]).unwrap();
    let repeated =
        ScenarioCaseMetadata::reviewed(ScenarioCaseId::parse("repeated-case").unwrap(), 1).unwrap();
    metadata[0].cases = vec![repeated.clone(), repeated];
    let error = ExecutionPartition::from_metadata(
        &metadata,
        ExecutionTarget::new(AutomationMode::Automated, AcceptanceEnvironment::Headless),
    )
    .unwrap_err();
    assert!(error.contains("duplicate execution identity"), "{error}");
    assert!(error.contains("repeated-case"), "{error}");
}

#[test]
fn reviewed_case_ordinals_ignore_descriptions_comments_and_blank_lines() {
    let mut feature = Feature::parse(
        format!(
            "Feature: Outline\n\n  {TAGS}\n  Scenario Outline: Contract scenario\n    \
             Given a setup step\n    When <action>\n    Then observed\n    Examples: described \
             rows\n      first description line\n      second description line\n\n      \
             | case_id | action |\n      | first-case | an action |\n      # row \
             separator\n\n      \
             | second-case | an action |\n"
        ),
        GherkinEnv::default(),
    )
    .unwrap();
    feature.path = Some(PathBuf::from("described-outline.feature"));

    let metadata = validate_feature_schema(&[feature]).unwrap();

    assert_eq!(
        metadata[0]
            .cases
            .iter()
            .map(ScenarioCaseMetadata::row_ordinal)
            .collect::<Vec<_>>(),
        [1, 2]
    );
}

#[test]
fn outline_case_ordinals_do_not_infer_missing_table_source_positions() {
    let mut feature = Feature::parse(
        format!(
            "Feature: Outline\n\n  {TAGS}\n  Scenario Outline: Contract scenario\n    \
             Given a setup step\n    When <action>\n    Then observed\n\n    Examples:\n      \
             | case_id | action |\n      | first-case | an action |\n"
        ),
        GherkinEnv::default(),
    )
    .unwrap();
    feature.path = Some(PathBuf::from("missing-table-position.feature"));
    feature.scenarios[0].examples[0]
        .table
        .as_mut()
        .unwrap()
        .position
        .line = 0;

    let metadata = validate_feature_schema(&[feature]).unwrap();

    assert_eq!(metadata[0].cases[0].row_ordinal(), 1);
}

#[test]
fn schema_review_rejects_unresolved_outline_placeholders_before_execution() {
    let mut feature = Feature::parse(
        format!(
            "Feature: Outline\n\n  {TAGS}\n  Scenario Outline: Contract scenario\n    \
             Given a setup step\n    When <missing>\n    Then observed\n\n    Examples:\n      \
             | case_id | action |\n      | first-case | an action |\n"
        ),
        GherkinEnv::default(),
    )
    .unwrap();
    feature.path = Some(PathBuf::from("unresolved-outline.feature"));

    let error = validate_feature_schema(&[feature]).unwrap_err();
    let display = error.to_string();

    assert!(
        display.contains("scenario examples cannot be expanded"),
        "{display}"
    );
    assert!(display.contains("missing"), "{display}");
    assert_eq!(
        error
            .violations()
            .iter()
            .filter(|violation| violation.contains("cannot be expanded"))
            .count(),
        1
    );
}

#[test]
fn schema_requires_canonical_scenario_keywords_and_examples_pairing() {
    let with_examples =
        "\n\n    Examples:\n      | case_id | action |\n      | first-case | an action |\n";
    let scenario_with_examples = Feature::parse(
        format!(
            "Feature: Outline\n\n  {TAGS}\n  Scenario: Contract scenario\n    Given a setup\n    \
             When an action\n    Then observed{with_examples}"
        ),
        GherkinEnv::default(),
    )
    .unwrap();
    let error = validate_feature_schema(&[scenario_with_examples])
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("`Scenario` must not declare Examples"),
        "{error}"
    );

    let outline_without_examples = Feature::parse(
        format!(
            "Feature: Outline\n\n  {TAGS}\n  Scenario Outline: Contract scenario\n    \
             Given a setup\n    When an action\n    Then observed\n"
        ),
        GherkinEnv::default(),
    )
    .unwrap();
    let error = validate_feature_schema(&[outline_without_examples])
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("Scenario Outline requires at least one Examples table"),
        "{error}"
    );

    for (keyword, examples) in [("Scenario Template", with_examples), ("Example", "")] {
        let feature = Feature::parse(
            format!(
                "Feature: Outline\n\n  {TAGS}\n  {keyword}: Contract scenario\n    \
                 Given a setup\n    When an action\n    Then observed{examples}"
            ),
            GherkinEnv::default(),
        )
        .unwrap();
        let error = validate_feature_schema(&[feature]).unwrap_err().to_string();
        assert!(
            error.contains("noncanonical scenario keyword"),
            "{keyword}: {error}"
        );
        assert!(error.contains(keyword), "{keyword}: {error}");
    }
}
