#[test]
fn changed_source_fails_cached_reuse_in_text_and_json_reports() {
    let repo = init_scratch_repo();
    let root = repo.path();
    let step = test_step("source stability", "true", vec![]);
    let mut cache = StepCache::load(root);
    let config = StepRunConfig {
        index: 0,
        timeout: Duration::from_secs(5),
        log_dir: Some(root),
    };

    let first = run_or_reuse_step(
        &step,
        root,
        &config,
        Some(StepCacheEntry {
            cache: &mut cache,
            fingerprint: "stable-fingerprint",
            reuse: true,
        }),
    )
    .unwrap();
    assert_eq!(first.outcome, StepOutcome::Passed);

    let expected = whole_tree_source_identity(root).unwrap();
    std::fs::write(root.join("tracked.txt"), b"changed during verifier run\n").unwrap();
    let report = run_or_reuse_step_with_source_identity(
        &step,
        root,
        &config,
        Some(StepCacheEntry {
            cache: &mut cache,
            fingerprint: "stable-fingerprint",
            reuse: true,
        }),
        &expected,
    )
    .unwrap();

    let StepOutcome::Failed(reason) = &report.outcome else {
        panic!("changed source must fail instead of returning a cached pass");
    };
    assert!(reason.contains("workspace sources changed"), "{reason}");

    let text = format_step_report(&report, 1, 1);
    assert!(text.contains("failed source stability"), "{text}");
    assert!(text.contains("workspace sources changed"), "{text}");

    let summary = VerifySummary {
        tier: VerifyTier::Fast,
        mode: VerifyMode::Check,
        duration: Duration::ZERO,
        log_dir: root.join("logs"),
        reports: vec![report],
    };
    let json = summary.to_json();
    assert_eq!(json["passed"], false);
    assert_eq!(json["steps"][0]["status"], "failed");
    assert!(json["steps"][0]["detail"]
        .as_str()
        .is_some_and(|detail| detail.contains("workspace sources changed")));
}
