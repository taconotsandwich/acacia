use super::*;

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

fn trx(outcome: &str) -> String {
    format!(
        concat!(
            r#"<TestRun xmlns="{namespace}"><TestDefinitions><UnitTest id="fact">"#,
            r#"<TestMethod className="Acacia.Tests.Contract" name="ProvesBehavior" />"#,
            r#"</UnitTest></TestDefinitions><Results><UnitTestResult testId="fact" "#,
            r#"executionId="run" outcome="{outcome}" testName="ProvesBehavior" /></Results>"#,
            r#"<ResultSummary outcome="Completed"><Counters total="1" executed="1" "#,
            r#"passed="1" failed="0" error="0" timeout="0" aborted="0" inconclusive="0" "#,
            r#"passedButRunAborted="0" notRunnable="0" notExecuted="0" disconnected="0" "#,
            r#"warning="0" completed="0" inProgress="0" pending="0" /></ResultSummary></TestRun>"#,
        ),
        namespace = TEAM_TEST_NAMESPACE,
        outcome = outcome,
    )
}

#[test]
fn checks_the_named_trx_file() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("results.trx");
    let args = || vec![path.to_str().unwrap().to_owned()];
    std::fs::write(&path, trx("Passed")).unwrap();
    assert_eq!(check(args()), Ok(()));
    std::fs::write(&path, trx("Failed")).unwrap();
    let error = check(args()).unwrap_err();
    assert!(error.contains("reported outcome `Failed`"), "{error}");
    std::fs::remove_file(&path).unwrap();
    let error = check(args()).unwrap_err();
    assert!(error.starts_with("read TRX evidence"), "{error}");
}

#[test]
fn takes_exactly_one_path() {
    for args in [Vec::new(), vec!["a.trx".to_owned(), "b.trx".to_owned()]] {
        assert_eq!(check(args).unwrap_err(), USAGE);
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

fn qualify(xml: &str) -> Result<String, String> {
    TrxObservation::parse(xml.as_bytes()).map(|observation| observation.summary())
}

#[test]
fn qualifies_exact_count_and_multiple_results_for_one_theory_definition() {
    let detail = qualify(&exact_document()).unwrap();
    assert!(detail.contains("exactly 3"), "{detail}");
}

#[test]
fn rejects_counterfeit_structural_namespaces() {
    let namespace_free =
        exact_document().replace(&format!(r#" xmlns="{TEAM_TEST_NAMESPACE}""#), "");
    let error = qualify(&namespace_free).unwrap_err();
    assert!(error.contains("namespace `<none>`"), "{error}");

    let foreign_results =
        exact_document().replace("<Results>", r#"<Results xmlns="urn:counterfeit">"#);
    let error = qualify(&foreign_results).unwrap_err();
    assert!(
        error.contains("structural element `Results` used namespace `urn:counterfeit`"),
        "{error}"
    );

    let namespace_free_method =
        exact_document().replacen("<TestMethod ", r#"<TestMethod xmlns="" "#, 1);
    let error = qualify(&namespace_free_method).unwrap_err();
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
    let error = qualify(&omitted_summary).unwrap_err();
    assert!(error.contains("0 direct ResultSummary"), "{error}");

    let duplicate_summary = exact_document().replace("</TestRun>", &format!("{summary}</TestRun>"));
    let error = qualify(&duplicate_summary).unwrap_err();
    assert!(error.contains("2 direct ResultSummary"), "{error}");

    let unfinished = exact_document().replace(
        r#"<ResultSummary outcome="Completed">"#,
        r#"<ResultSummary outcome="InProgress">"#,
    );
    let error = qualify(&unfinished).unwrap_err();
    assert!(error.contains("outcome `InProgress`"), "{error}");

    let counter_element = counters(3);
    let omitted_counters = exact_document().replace(&counter_element, "");
    let error = qualify(&omitted_counters).unwrap_err();
    assert!(error.contains("0 direct Counters"), "{error}");

    let duplicate_counters = exact_document().replace(
        &counter_element,
        &format!("{counter_element}{counter_element}"),
    );
    let error = qualify(&duplicate_counters).unwrap_err();
    assert!(error.contains("2 direct Counters"), "{error}");
}

#[test]
fn rejects_mismatched_or_omitted_counters() {
    for name in ["total", "executed", "passed"] {
        let mismatched =
            exact_document().replace(&format!(r#"{name}="3""#), &format!(r#"{name}="2""#));
        let error = qualify(&mismatched).unwrap_err();
        assert!(
            error.contains(&format!("Counters `{name}` was 2")),
            "{error}"
        );
    }

    for name in ZERO_COUNTER_NAMES {
        let nonzero =
            exact_document().replace(&format!(r#"{name}="0""#), &format!(r#"{name}="1""#));
        let error = qualify(&nonzero).unwrap_err();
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
        let error = qualify(&omitted).unwrap_err();
        assert!(
            error.contains(&format!("omitted non-empty `{name}`")),
            "{error}"
        );
    }
}

#[test]
fn does_not_gate_dotnet_display_names() {
    let renamed = document(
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
    let detail = qualify(&renamed).unwrap();
    assert!(detail.contains("exactly 3 passed dotnet tests"), "{detail}");
}

#[test]
fn rejects_unknown_result_ids_and_unbound_definitions() {
    let unknown = exact_document().replace(r#"testId="fact""#, r#"testId="substitute""#);
    let error = qualify(&unknown).unwrap_err();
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
    let error = qualify(&extra_definition).unwrap_err();
    assert!(error.contains("result/definition IDs differ"), "{error}");

    let duplicate_results = exact_document().replace("</TestRun>", "<Results /></TestRun>");
    let error = qualify(&duplicate_results).unwrap_err();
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
    let error = qualify(&duplicated).unwrap_err();
    assert!(error.contains("duplicated result"), "{error}");

    for outcome in ["Failed", "NotExecuted", "Skipped"] {
        let invalid =
            exact_document().replacen(r#"outcome="Passed""#, &format!(r#"outcome="{outcome}""#), 1);
        let error = qualify(&invalid).unwrap_err();
        assert!(error.contains(&format!("outcome `{outcome}`")), "{error}");
    }
}

#[test]
fn repeated_theory_display_names_qualify() {
    let fact_display = "Acacia.Tests.Contract.ProvesBehavior";
    let display = "Acacia.Tests.Contract.ProvesCases(value: truncated···)";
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

    let detail = qualify(&repeated_display).unwrap();
    assert!(detail.contains("exactly 3 passed dotnet tests"), "{detail}");
}

#[test]
fn rejects_malformed_xml() {
    let malformed = qualify("<TestRun>").unwrap_err();
    assert!(malformed.contains("malformed XML"), "{malformed}");
}
