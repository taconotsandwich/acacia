use super::*;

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
