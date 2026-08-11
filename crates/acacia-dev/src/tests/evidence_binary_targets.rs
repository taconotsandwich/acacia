#[test]
fn libtest_evidence_maps_hyphenated_binary_names_to_rust_crate_names() {
    let policy = EvidencePolicy::libtest(
        LibtestSelection::new(None, false, false),
        vec![LibtestSuite::new(
            "acacia-scripting-build",
            CargoTestTarget::Bin("acacia-build"),
            vec!["binary::sentinel"]
        )
        .with_passed_inventory(vec!["binary::sentinel"])],
    );
    let stdout = "running 1 test\n\
        test binary::sentinel ... ok\n\
        test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n";
    let stderr = "Running unittests src/bin/acacia_build.rs \
        (target/debug/deps/acacia_build-aaaaaaaa)\n";

    let detail = policy.qualify(Some(stdout), Some(stderr), 0, 0).unwrap();

    assert!(detail.contains("1 executed test"), "{detail}");
}

#[test]
fn libtest_evidence_rejects_a_different_normalized_binary_name() {
    let policy = EvidencePolicy::libtest(
        LibtestSelection::new(None, false, false),
        vec![LibtestSuite::new(
            "acacia-scripting-build",
            CargoTestTarget::Bin("acacia-build"),
            vec!["binary::sentinel"]
        )
        .with_passed_inventory(vec!["binary::sentinel"])],
    );
    let stdout = "running 1 test\n\
        test binary::sentinel ... ok\n\
        test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n";
    let stderr = "Running unittests src/bin/substitute_build.rs \
        (target/debug/deps/substitute_build-aaaaaaaa)\n";

    let error = policy
        .qualify(Some(stdout), Some(stderr), 0, 0)
        .unwrap_err();

    assert!(error.contains("target identity mismatch"), "{error}");
}
