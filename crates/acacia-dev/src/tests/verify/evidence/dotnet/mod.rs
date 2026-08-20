use super::*;
use crate::verify::evidence::{DotnetTestCommand, DotnetTestIdentity, DotnetTrxArtifact};

const TRX_DIRECTORY: &str = "target/acacia-dev/dotnet-test-results/unit-test";
const TRX_PATH: &str = "target/acacia-dev/dotnet-test-results/unit-test/results.trx";
const TEAM_TEST_NAMESPACE: &str = "http://microsoft.com/schemas/VisualStudio/TeamTest/2010";
const ZERO_COUNTER_NAMES: &[&str] = &[
    "failed",
    "error",
    "timeout",
    "aborted",
    "inconclusive",
    "passedButRunAborted",
    "notRunnable",
    "notExecuted",
    "disconnected",
    "warning",
    "completed",
    "inProgress",
    "pending",
];

fn target_command() -> DotnetTestCommand {
    DotnetTestCommand::new(
        "Tests.csproj",
        None,
        None,
        Vec::new(),
        DotnetTrxArtifact::new(TRX_DIRECTORY, TRX_PATH),
    )
}

fn target() -> DotnetTestTarget {
    DotnetTestTarget {
        command: target_command(),
        required_tests: vec![
            DotnetTestIdentity::fact("Acacia.Tests.Contract.ProvesBehavior"),
            DotnetTestIdentity::theory(
                "Acacia.Tests.Contract.ProvesCases",
                vec![
                    "Acacia.Tests.Contract.ProvesCases(value: 1)",
                    "Acacia.Tests.Contract.ProvesCases(value: 2)",
                ],
            ),
        ],
        passed_inventory: Some(vec![
            "Acacia.Tests.Contract.ProvesBehavior".to_owned(),
            "Acacia.Tests.Contract.ProvesCases(value: 1)".to_owned(),
            "Acacia.Tests.Contract.ProvesCases(value: 2)".to_owned(),
        ]),
    }
}

fn definition(id: &str, class: &str, method: &str) -> String {
    format!(r#"<UnitTest id="{id}"><TestMethod className="{class}" name="{method}" /></UnitTest>"#)
}

fn result(id: &str, execution: &str, outcome: &str, display: &str) -> String {
    format!(
        r#"<UnitTestResult testId="{id}" executionId="{execution}" outcome="{outcome}" testName="{display}" />"#
    )
}

fn counters(total: usize) -> String {
    format!(
        r#"<Counters total="{total}" executed="{total}" passed="{total}" failed="0" error="0" timeout="0" aborted="0" inconclusive="0" passedButRunAborted="0" notRunnable="0" notExecuted="0" disconnected="0" warning="0" completed="0" inProgress="0" pending="0" />"#
    )
}

fn document(definitions: &[String], results: &[String]) -> String {
    format!(
        r#"<TestRun xmlns="{TEAM_TEST_NAMESPACE}"><TestDefinitions>{}</TestDefinitions><Results>{}</Results><ResultSummary outcome="Completed">{}</ResultSummary></TestRun>"#,
        definitions.join(""),
        results.join(""),
        counters(results.len())
    )
}

fn exact_document() -> String {
    document(
        &[
            definition("fact", "Acacia.Tests.Contract", "ProvesBehavior"),
            definition("theory", "Acacia.Tests.Contract", "ProvesCases"),
        ],
        &[
            result(
                "fact",
                "fact-execution",
                "Passed",
                "Acacia.Tests.Contract.ProvesBehavior",
            ),
            result(
                "theory",
                "case-one",
                "Passed",
                "Acacia.Tests.Contract.ProvesCases(value: 1)",
            ),
            result(
                "theory",
                "case-two",
                "Passed",
                "Acacia.Tests.Contract.ProvesCases(value: 2)",
            ),
        ],
    )
}

fn qualify(target: &DotnetTestTarget, xml: &str) -> Result<String, String> {
    qualify_dotnet_test(
        target,
        Some("console output is captured but is not identity evidence"),
        Some(""),
        &[EvidenceArtifact {
            path: TRX_PATH,
            bytes: xml.as_bytes(),
        }],
    )
}

#[test]
fn qualifies_exact_count_and_multiple_results_for_one_theory_definition() {
    let detail = qualify(&target(), &exact_document()).unwrap();
    assert!(detail.contains("exactly 3"), "{detail}");
    assert!(detail.contains("2 required identities"), "{detail}");
}

#[test]
fn exposes_sorted_method_and_display_rows_for_review() {
    let xml = exact_document();
    let review = review_dotnet_test(
        &target(),
        true,
        &[EvidenceArtifact {
            path: TRX_PATH,
            bytes: xml.as_bytes(),
        }],
    )
    .unwrap();
    let payload: serde_json::Value = serde_json::from_str(review.contents()).unwrap();
    assert_eq!(payload["kind"], "dotnet");
    assert_eq!(payload["rows"].as_array().unwrap().len(), 3);
    assert_eq!(
        payload["rows"][0]["methodIdentity"],
        "Acacia.Tests.Contract.ProvesBehavior"
    );
    assert_eq!(
        payload["rows"][0]["display"],
        "Acacia.Tests.Contract.ProvesBehavior"
    );
}

#[test]
fn rejects_counterfeit_structural_namespaces() {
    let namespace_free =
        exact_document().replace(&format!(r#" xmlns="{TEAM_TEST_NAMESPACE}""#), "");
    let error = qualify(&target(), &namespace_free).unwrap_err();
    assert!(error.contains("namespace `<none>`"), "{error}");

    let foreign_results =
        exact_document().replace("<Results>", r#"<Results xmlns="urn:counterfeit">"#);
    let error = qualify(&target(), &foreign_results).unwrap_err();
    assert!(
        error.contains("structural element `Results` used namespace `urn:counterfeit`"),
        "{error}"
    );

    let namespace_free_method =
        exact_document().replacen("<TestMethod ", r#"<TestMethod xmlns="" "#, 1);
    let error = qualify(&target(), &namespace_free_method).unwrap_err();
    assert!(
        error.contains("structural element `TestMethod` used namespace `<none>`"),
        "{error}"
    );
}

#[test]
fn requires_one_completed_direct_result_summary_and_counters() {
    let summary = format!(
        r#"<ResultSummary outcome="Completed">{}</ResultSummary>"#,
        counters(3)
    );
    let omitted_summary = exact_document().replace(&summary, "");
    let error = qualify(&target(), &omitted_summary).unwrap_err();
    assert!(error.contains("0 direct ResultSummary"), "{error}");

    let duplicate_summary = exact_document().replace("</TestRun>", &format!("{summary}</TestRun>"));
    let error = qualify(&target(), &duplicate_summary).unwrap_err();
    assert!(error.contains("2 direct ResultSummary"), "{error}");

    let unfinished = exact_document().replace(
        r#"<ResultSummary outcome="Completed">"#,
        r#"<ResultSummary outcome="InProgress">"#,
    );
    let error = qualify(&target(), &unfinished).unwrap_err();
    assert!(error.contains("outcome `InProgress`"), "{error}");

    let counter_element = counters(3);
    let omitted_counters = exact_document().replace(&counter_element, "");
    let error = qualify(&target(), &omitted_counters).unwrap_err();
    assert!(error.contains("0 direct Counters"), "{error}");

    let duplicate_counters = exact_document().replace(
        &counter_element,
        &format!("{counter_element}{counter_element}"),
    );
    let error = qualify(&target(), &duplicate_counters).unwrap_err();
    assert!(error.contains("2 direct Counters"), "{error}");
}

#[test]
fn rejects_mismatched_or_omitted_counters() {
    for name in ["total", "executed", "passed"] {
        let mismatched =
            exact_document().replace(&format!(r#"{name}="3""#), &format!(r#"{name}="2""#));
        let error = qualify(&target(), &mismatched).unwrap_err();
        assert!(
            error.contains(&format!("Counters `{name}` was 2")),
            "{error}"
        );
    }

    for name in ZERO_COUNTER_NAMES {
        let nonzero =
            exact_document().replace(&format!(r#"{name}="0""#), &format!(r#"{name}="1""#));
        let error = qualify(&target(), &nonzero).unwrap_err();
        assert!(
            error.contains(&format!("Counters `{name}` was 1")),
            "{error}"
        );
    }

    for name in ["total", "executed", "passed"]
        .into_iter()
        .chain(ZERO_COUNTER_NAMES.iter().copied())
    {
        let value = if ["total", "executed", "passed"].contains(&name) {
            3
        } else {
            0
        };
        let omitted = exact_document().replace(&format!(r#" {name}="{value}""#), "");
        let error = qualify(&target(), &omitted).unwrap_err();
        assert!(
            error.contains(&format!("omitted non-empty `{name}`")),
            "{error}"
        );
    }
}

#[test]
fn rejects_display_name_spoofing_of_the_actual_method_identity() {
    let spoofed = document(
        &[
            definition("fact", "Acacia.Tests.Contract", "UnrelatedBehavior"),
            definition("theory", "Acacia.Tests.Contract", "ProvesCases"),
        ],
        &[
            result(
                "fact",
                "fact-execution",
                "Passed",
                "Acacia.Tests.Contract.ProvesBehavior",
            ),
            result(
                "theory",
                "case-one",
                "Passed",
                "Acacia.Tests.Contract.ProvesCases(value: 1)",
            ),
            result(
                "theory",
                "case-two",
                "Passed",
                "Acacia.Tests.Contract.ProvesCases(value: 2)",
            ),
        ],
    );
    let error = qualify(&target(), &spoofed).unwrap_err();
    assert!(error.contains("ProvesBehavior"), "{error}");
    assert!(error.contains("exact displays"), "{error}");
}

#[test]
fn rejects_unknown_result_ids_and_unbound_definitions() {
    let unknown = exact_document().replace(r#"testId="fact""#, r#"testId="substitute""#);
    let error = qualify(&target(), &unknown).unwrap_err();
    assert!(
        error.contains("unknown UnitTest id `substitute`"),
        "{error}"
    );

    let extra_definition = exact_document().replace(
        "</TestDefinitions>",
        &format!(
            "{}</TestDefinitions>",
            definition("extra", "Acacia.Tests.Contract", "Unreviewed")
        ),
    );
    let error = qualify(&target(), &extra_definition).unwrap_err();
    assert!(error.contains("result/definition IDs differ"), "{error}");

    let duplicate_results = exact_document().replace("</TestRun>", "<Results /></TestRun>");
    let error = qualify(&target(), &duplicate_results).unwrap_err();
    assert!(error.contains("expected exactly one"), "{error}");
}

#[test]
fn rejects_duplicate_executions_and_nonpassing_outcomes() {
    let duplicated = exact_document().replace(
        "</Results>",
        &format!(
            "{}</Results>",
            result(
                "fact",
                "fact-execution",
                "Passed",
                "Acacia.Tests.Contract.ProvesBehavior"
            )
        ),
    );
    let error = qualify(&target(), &duplicated).unwrap_err();
    assert!(error.contains("duplicated result"), "{error}");

    for outcome in ["Failed", "NotExecuted", "Skipped"] {
        let invalid =
            exact_document().replacen(r#"outcome="Passed""#, &format!(r#"outcome="{outcome}""#), 1);
        let error = qualify(&target(), &invalid).unwrap_err();
        assert!(error.contains(&format!("outcome `{outcome}`")), "{error}");
    }
}

#[test]
fn recorded_passed_inventory_rejects_equal_count_substitution() {
    let recorded_target = DotnetTestTarget {
        command: target_command(),
        required_tests: vec![DotnetTestIdentity::fact(
            "Acacia.Tests.Contract.ProvesBehavior",
        )],
        passed_inventory: Some(vec![
            "Acacia.Tests.Contract.ProvesBehavior".to_owned(),
            "Acacia.Tests.Contract.Unreviewed".to_owned(),
        ]),
    };
    let original = document(
        &[
            definition("fact", "Acacia.Tests.Contract", "ProvesBehavior"),
            definition("other", "Acacia.Tests.Contract", "Unreviewed"),
        ],
        &[
            result(
                "fact",
                "fact-execution",
                "Passed",
                "Acacia.Tests.Contract.ProvesBehavior",
            ),
            result(
                "other",
                "other-execution",
                "Passed",
                "Acacia.Tests.Contract.Unreviewed",
            ),
        ],
    );
    qualify(&recorded_target, &original).unwrap();

    let mut unrecorded = recorded_target.clone();
    unrecorded.passed_inventory = None;
    let error = qualify(&unrecorded, &original).unwrap_err();
    assert!(error.contains("no recorded passed inventory"), "{error}");
    assert!(error.contains("--record"), "{error}");

    let substituted = original.replace(
        "Acacia.Tests.Contract.Unreviewed",
        "Acacia.Tests.Contract.Substitute",
    );
    let error = qualify(&recorded_target, &substituted).unwrap_err();
    assert!(
        error.contains("no longer passing (1): Acacia.Tests.Contract.Unreviewed"),
        "{error}"
    );
    assert!(
        error.contains("not in the inventory (1): Acacia.Tests.Contract.Substitute"),
        "{error}"
    );
}

#[test]
fn a_theory_case_that_stops_running_still_drifts_when_the_name_set_shrinks() {
    let fact_display = "Acacia.Tests.Contract.ProvesBehavior";
    let first_display = "Acacia.Tests.Contract.ProvesCases(value: 1)";
    let missing_display = "Acacia.Tests.Contract.ProvesCases(value: 2)";
    let recorded_target = DotnetTestTarget {
        command: target_command(),
        required_tests: vec![DotnetTestIdentity::fact(fact_display)],
        passed_inventory: Some(vec![
            fact_display.to_owned(),
            first_display.to_owned(),
            missing_display.to_owned(),
        ]),
    };
    let one_case = document(
        &[
            definition("fact", "Acacia.Tests.Contract", "ProvesBehavior"),
            definition("theory", "Acacia.Tests.Contract", "ProvesCases"),
        ],
        &[
            result("fact", "fact-execution", "Passed", fact_display),
            result("theory", "case-one", "Passed", first_display),
        ],
    );

    let error = qualify(&recorded_target, &one_case).unwrap_err();
    assert!(
        error.contains(&format!("no longer passing (1): {missing_display}")),
        "{error}"
    );
}

#[test]
fn repeated_theory_display_names_qualify_when_the_distinct_set_matches_the_inventory() {
    let fact_display = "Acacia.Tests.Contract.ProvesBehavior";
    let display = "Acacia.Tests.Contract.ProvesCases(value: truncated···)";
    let recorded_target = DotnetTestTarget {
        command: target_command(),
        required_tests: vec![DotnetTestIdentity::fact(fact_display)],
        passed_inventory: Some(vec![fact_display.to_owned(), display.to_owned()]),
    };
    let repeated_display = document(
        &[
            definition("fact", "Acacia.Tests.Contract", "ProvesBehavior"),
            definition("theory", "Acacia.Tests.Contract", "ProvesCases"),
        ],
        &[
            result("fact", "fact-execution", "Passed", fact_display),
            result("theory", "case-one", "Passed", display),
            result("theory", "case-two", "Passed", display),
        ],
    );

    let detail = qualify(&recorded_target, &repeated_display).unwrap();
    assert!(detail.contains("exactly 3 passed dotnet tests"), "{detail}");
}

#[test]
fn requires_exactly_the_bound_fresh_trx_artifact() {
    let xml = exact_document();
    let missing = qualify_dotnet_test(&target(), Some(""), Some(""), &[]).unwrap_err();
    assert!(missing.contains("exactly one TRX"), "{missing}");

    let wrong_path = qualify_dotnet_test(
        &target(),
        Some(""),
        Some(""),
        &[EvidenceArtifact {
            path: "target/acacia-dev/dotnet-test-results/other/results.trx",
            bytes: xml.as_bytes(),
        }],
    )
    .unwrap_err();
    assert!(wrong_path.contains("does not match"), "{wrong_path}");

    let malformed = qualify(&target(), "<TestRun>").unwrap_err();
    assert!(malformed.contains("malformed XML"), "{malformed}");
}
