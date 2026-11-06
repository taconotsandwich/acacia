use std::path::PathBuf;

use cucumber::gherkin::{Feature, GherkinEnv};

use super::*;

const TAGS: &str = "@scenario:runtime-outline-001 \
    @requirement:runtime.outline \
    @criticality:required \
    @oracle:state-transition \
    @independence:independently-derived \
    @automation:automated \
    @timestep:1/60 \
    @randomness:none \
    @environment:headless \
    @adapter:runtime-play";

fn outline(examples: &str) -> Feature {
    let mut feature = Feature::parse(
        format!(
            "Feature: Runtime identity\n\n  {TAGS}\n  Scenario Outline: row <value>\n    \
             Given a setup step\n    When <value>\n    Then observed\n\n{examples}"
        ),
        GherkinEnv::default(),
    )
    .unwrap();
    feature.path = Some(PathBuf::from("runtime-identity.feature"));
    feature
}

#[test]
fn case_ids_are_closed_canonical_values() {
    assert_eq!(
        ScenarioCaseId::parse("first-case").unwrap().as_str(),
        "first-case"
    );
    for invalid in [
        "",
        "First-case",
        "-first",
        "first-",
        "first_case",
        "first--case",
    ] {
        assert!(
            ScenarioCaseId::parse(invalid).is_err(),
            "`{invalid}` unexpectedly parsed"
        );
    }
    assert!(
        ScenarioCaseMetadata::reviewed(ScenarioCaseId::parse("first-case").unwrap(), 0)
            .unwrap_err()
            .contains("must be positive")
    );
}

#[test]
fn ordinary_runtime_scenarios_have_no_case_identity() {
    let feature = Feature::parse(
        format!(
            "Feature: Runtime identity\n\n  {TAGS}\n  Scenario: ordinary\n    Given setup\n    \
             When action\n    Then observed\n"
        ),
        GherkinEnv::default(),
    )
    .unwrap();
    let execution_id = runtime_scenario_execution_id(&feature.scenarios[0]).unwrap();
    assert_eq!(execution_id.scenario_id().as_str(), "runtime-outline-001");
    assert_eq!(execution_id.case_id(), None);
}

#[test]
fn expanded_rows_extract_the_exact_case_from_each_examples_table() {
    let expanded = outline(
        "    Examples: first table\n      | case_id | value |\n      | first-case | first |\n\n    \
         Examples: second table\n      | case_id | value |\n      | second-case | second |\n",
    )
    .expand_examples()
    .unwrap();
    assert_eq!(expanded.scenarios.len(), 2);
    assert_eq!(
        expanded
            .scenarios
            .iter()
            .map(runtime_scenario_execution_id)
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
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
fn runtime_case_extraction_uses_values_when_descriptions_and_row_gaps_shift_lines() {
    let unexpanded = outline(
        "    Examples: described rows\n      first description line\n      second description \
         line\n\n      | case_id | value |\n      | first-case | first |\n      \
         # separator between rows\n\n      \
         | second-case | second |\n",
    );
    let physical_row_lines = [14, 17];
    let expanded = unexpanded.expand_examples().unwrap();
    let expanded_position_lines = expanded
        .scenarios
        .iter()
        .map(|scenario| scenario.position.line)
        .collect::<Vec<_>>();

    assert_eq!(expanded_position_lines, [11, 12]);
    assert_ne!(expanded_position_lines, physical_row_lines);
    assert_eq!(
        expanded
            .scenarios
            .iter()
            .map(runtime_scenario_execution_id)
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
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
fn runtime_identity_rejects_unexpanded_missing_duplicate_and_malformed_rows() {
    let unexpanded = outline(
        "    Examples:\n      | case_id | value |\n      | first-case | first |\n      \
         | second-case | second |\n",
    );
    assert!(
        runtime_scenario_execution_id(&unexpanded.scenarios[0])
            .unwrap_err()
            .contains("not expanded")
    );

    let expanded = unexpanded.expand_examples().unwrap();
    let mut duplicate_tables = expanded.scenarios[0].clone();
    duplicate_tables
        .examples
        .push(duplicate_tables.examples[0].clone());
    assert!(
        runtime_scenario_execution_id(&duplicate_tables)
            .unwrap_err()
            .contains("exactly one")
    );

    let mut duplicate_rows = expanded.scenarios[0].clone();
    let extra_row = duplicate_rows.examples[0].table.as_ref().unwrap().rows[1].clone();
    duplicate_rows.examples[0]
        .table
        .as_mut()
        .unwrap()
        .rows
        .push(extra_row);
    assert!(
        runtime_scenario_execution_id(&duplicate_rows)
            .unwrap_err()
            .contains("one expanded Examples row")
    );

    let mut malformed_case = expanded.scenarios[0].clone();
    malformed_case.examples[0].table.as_mut().unwrap().rows[1][0] = "Not-canonical".to_owned();
    assert!(
        runtime_scenario_execution_id(&malformed_case)
            .unwrap_err()
            .contains("malformed Scenario Outline case ID")
    );
}

#[test]
fn runtime_identity_rejects_noncanonical_scenario_kinds_and_pairings() {
    let with_examples =
        "\n\n    Examples:\n      | case_id | value |\n      | first-case | first |\n";
    for (keyword, examples, expected) in [
        (
            "Scenario",
            with_examples,
            "`Scenario` `runtime-outline-001` must not declare Examples",
        ),
        ("Scenario Outline", "", "unexpanded Scenario Outline"),
        (
            "Scenario Template",
            with_examples,
            "noncanonical keyword `Scenario Template`",
        ),
        ("Example", "", "noncanonical keyword `Example`"),
    ] {
        let feature = Feature::parse(
            format!(
                "Feature: Runtime identity\n\n  {TAGS}\n  {keyword}: row\n    Given setup\n    \
                 When action\n    Then observed{examples}"
            ),
            GherkinEnv::default(),
        )
        .unwrap();
        let error = runtime_scenario_execution_id(&feature.scenarios[0]).unwrap_err();
        assert!(error.contains(expected), "{keyword}: {error}");
    }
}
