use super::*;

#[test]
fn summary_counts_the_reviewed_feature_corpus() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("acceptance crate lives at <repo>/crates/acacia-acceptance");
    let summary = acceptance_summary(root).unwrap();
    assert_eq!(summary.definitions, 57);
    assert_eq!(summary.executions, 85);
    assert!(summary.acceptance_digest.as_str().starts_with("sha256:"));
    assert!(
        summary
            .feature_corpus_digest
            .as_str()
            .starts_with("sha256:")
    );
}

#[test]
fn summary_takes_one_output_path() {
    for args in [Vec::new(), vec!["a.json".to_owned(), "b.json".to_owned()]] {
        assert_eq!(write_acceptance_summary(&args).unwrap_err(), USAGE);
    }
}
