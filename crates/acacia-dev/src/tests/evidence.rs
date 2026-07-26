fn qualified_libtest_policy(required_tests: Vec<&'static str>) -> EvidencePolicy {
    EvidencePolicy::libtest(
        "fixture-package",
        CargoTestTarget::Lib,
        Some("contract::"),
        required_tests,
        1,
    )
}

fn successful_libtest_output() -> &'static str {
    "running 1 test\n\
     test contract::proves_behavior ... ok\n\n\
     test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s\n"
}

#[test]
fn libtest_evidence_qualifies_a_named_executed_test() {
    let detail = qualified_libtest_policy(vec!["contract::proves_behavior"])
        .qualify(Some(successful_libtest_output()), Some(""), 0, 0)
        .unwrap();

    assert!(detail.contains("1 executed tests"));
    assert!(detail.contains("1 libtest suite"));
}

#[test]
fn libtest_evidence_rejects_zero_executed_tests() {
    let output = "running 0 tests\n\n\
                  test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out; finished in 0.00s\n";
    let error = qualified_libtest_policy(vec![])
        .qualify(Some(output), Some(""), 0, 0)
        .unwrap_err();

    assert!(error.contains("executed 0 tests"), "{error}");
}

#[test]
fn libtest_evidence_rejects_a_missing_required_name() {
    let error = qualified_libtest_policy(vec!["contract::different_behavior"])
        .qualify(Some(successful_libtest_output()), Some(""), 0, 0)
        .unwrap_err();

    assert!(error.contains("was not discovered"), "{error}");
}

#[test]
fn libtest_evidence_rejects_an_ignored_required_test() {
    let output = "running 2 tests\n\
                  test contract::other_behavior ... ok\n\
                  test contract::proves_behavior ... ignored\n\n\
                  test result: ok. 1 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.00s\n";
    let error = qualified_libtest_policy(vec!["contract::proves_behavior"])
        .qualify(Some(output), Some(""), 0, 0)
        .unwrap_err();

    assert!(error.contains("was ignored"), "{error}");
}

#[test]
fn libtest_evidence_rejects_malformed_summaries() {
    for output in [
        "running 1 test\n",
        "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n",
        "running 1 test\n\
         test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n",
        "running 2 tests\n\
         test contract::proves_behavior ... ok\n\
         test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n",
        "running 1 test\n\
         test contract::proves_behavior ... ignored\n\
         test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n",
        "running 1 test\n\
         test contract::proves_behavior ... ok\n\
         test result: ok. 1 passed; 0 failed; 0 ignored; finished in 0.00s\n",
        "running 1 test\n\
         test contract::proves_behavior ... UNKNOWN\n\
         test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n",
        "running 1 test\n\
         test contract::proves_behavior ... FAILED\n\
         test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n",
    ] {
        assert!(
            qualified_libtest_policy(vec![])
                .qualify(Some(output), Some(""), 0, 0)
                .is_err(),
            "malformed output qualified:\n{output}"
        );
    }
}

#[test]
fn libtest_evidence_rejects_duplicate_discovered_names() {
    let output = "running 2 tests\n\
                  test contract::proves_behavior ... ok\n\
                  test contract::proves_behavior ... ok\n\
                  test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n";
    let error = qualified_libtest_policy(vec![])
        .qualify(Some(output), Some(""), 0, 0)
        .unwrap_err();

    assert!(error.contains("duplicate test name"), "{error}");
}

#[test]
fn libtest_evidence_allows_the_same_name_in_separate_suites_when_all_pass() {
    let output = "running 1 test\n\
                  test contract::proves_behavior ... ok\n\
                  test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n\
                  running 1 test\n\
                  test contract::proves_behavior ... ok\n\
                  test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n";

    let detail = qualified_libtest_policy(vec!["contract::proves_behavior"])
        .qualify(Some(output), Some(""), 0, 0)
        .unwrap();
    assert!(detail.contains("2 executed tests"), "{detail}");
    assert!(detail.contains("2 libtest suites"), "{detail}");
}

#[test]
fn required_libtest_name_must_pass_in_every_suite_where_it_occurs() {
    let output = "running 1 test\n\
                  test contract::proves_behavior ... ok\n\
                  test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n\
                  running 1 test\n\
                  test contract::proves_behavior ... ignored\n\
                  test result: ok. 0 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.00s\n";

    let error = qualified_libtest_policy(vec!["contract::proves_behavior"])
        .qualify(Some(output), Some(""), 0, 0)
        .unwrap_err();
    assert!(error.contains("ignored in at least one"), "{error}");
}

#[test]
fn libtest_evidence_accounts_for_every_suite_status_line() {
    let output = "running 0 tests\n\
                  test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 0.00s\n\
                  running 1 test\n\
                  test contract::proves_behavior ... ok\n\
                  test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n";

    let detail = qualified_libtest_policy(vec!["contract::proves_behavior"])
        .qualify(Some(output), Some(""), 0, 0)
        .unwrap();
    assert!(detail.contains("2 libtest suites"), "{detail}");
}

#[test]
fn successful_exit_without_custom_harness_evidence_fails() {
    let temp = tempfile::tempdir().unwrap();
    let step = Step::command(
        "test.exit-zero-without-evidence",
        "exit zero without marker",
        "true",
        vec![],
    )
    .with_evidence(EvidencePolicy::custom_harness(
        "QUALIFIED count=1",
        "count=",
        1,
    ));

    let report = step
        .run(
            temp.path(),
            &StepRunConfig {
                index: 0,
                timeout: Duration::from_secs(5),
                log_dir: Some(temp.path()),
            },
        )
        .unwrap();

    let StepOutcome::Failed(reason) = report.outcome else {
        panic!("exit zero without evidence must fail qualification");
    };
    assert!(reason.contains("omitted success marker"), "{reason}");
}

#[test]
fn custom_harness_rejects_a_success_marker_with_zero_executions() {
    let policy = EvidencePolicy::custom_harness("HARNESS passed=0", "passed=", 1);
    let error = policy
        .qualify(Some("HARNESS passed=0"), Some(""), 0, 0)
        .unwrap_err();

    assert!(error.contains("reported count 0"), "{error}");
}

#[test]
fn custom_harness_rejects_repeated_success_markers() {
    let policy = EvidencePolicy::custom_harness("HARNESS selected=1", "selected=", 1);
    let error = policy
        .qualify(
            Some("HARNESS selected=1\nHARNESS selected=1\n"),
            Some(""),
            0,
            0,
        )
        .unwrap_err();

    assert!(error.contains("expected exactly once"), "{error}");
}

#[test]
fn custom_harness_rejects_repeated_numeric_count_prefixes() {
    let policy = EvidencePolicy::custom_harness("HARNESS selected=1", "selected=", 1);
    let error = policy
        .qualify(
            Some("diagnostic selected=99\nHARNESS selected=1\n"),
            Some(""),
            0,
            0,
        )
        .unwrap_err();

    assert!(error.contains("more than once"), "{error}");
}

#[test]
fn libtest_policy_filter_must_be_a_real_positional_filter() {
    let policy = EvidencePolicy::libtest(
        "fixture-package",
        CargoTestTarget::IntegrationTest("contract"),
        Some("contract"),
        vec![],
        1,
    );
    let error = policy
        .configuration_error(
            "cargo",
            &[
                "test",
                "-p",
                "fixture-package",
                "--test",
                "contract",
            ],
            0,
            0,
        )
        .unwrap();

    assert!(error.contains("does not match"), "{error}");
}

#[test]
fn cache_identity_includes_the_evidence_policy() {
    let temp = tempfile::tempdir().unwrap();
    let mut cache = StepCache::load(temp.path());
    let maintenance = Step::command(
        "test.same-id",
        "maintenance producer",
        "true",
        vec![],
    );
    let first = run_or_reuse_step(
        &maintenance,
        temp.path(),
        &StepRunConfig {
            index: 0,
            timeout: Duration::from_secs(5),
            log_dir: Some(temp.path()),
        },
        Some(StepCacheEntry {
            cache: &mut cache,
            fingerprint: "same-fingerprint",
            reuse: true,
        }),
    )
    .unwrap();
    assert_eq!(first.outcome, StepOutcome::Passed);
    let cache_path = temp.path().join("target/acacia-dev/step-cache.json");
    let serialized = std::fs::read_to_string(&cache_path).unwrap();
    assert!(serialized.contains("\"step_id\":\"test.same-id\""));
    assert!(serialized.contains("\"evidence_policy\":\"maintenance-command\""));

    let harness = Step::command(
        "test.same-id",
        "qualified harness",
        "sh",
        vec!["-c", "printf 'QUALIFIED count=1'"],
    )
    .with_evidence(EvidencePolicy::custom_harness(
        "QUALIFIED count=1",
        "count=",
        1,
    ));
    let second = run_or_reuse_step(
        &harness,
        temp.path(),
        &StepRunConfig {
            index: 1,
            timeout: Duration::from_secs(5),
            log_dir: Some(temp.path()),
        },
        Some(StepCacheEntry {
            cache: &mut cache,
            fingerprint: "same-fingerprint",
            reuse: true,
        }),
    )
    .unwrap();

    assert_eq!(
        second.outcome,
        StepOutcome::Passed,
        "a different evidence policy must not reuse the maintenance pass"
    );
    assert_eq!(second.id, "test.same-id");
    assert!(second.evidence_policy.starts_with("custom-harness:"));
    assert!(second.evidence.unwrap().contains("reported count 1"));
    let serialized = std::fs::read_to_string(cache_path).unwrap();
    assert!(serialized.contains("\"step_id\":\"test.same-id\""));
    assert!(serialized.contains("\"evidence_policy\":\"custom-harness:"));
}

#[test]
fn every_verifier_step_has_a_unique_valid_id_and_valid_policy() {
    let steps = all_steps();
    let mut ids = std::collections::BTreeSet::new();

    for step in &steps {
        assert!(step.id.is_valid(), "{}: {:?}", step.name, step.id);
        assert!(
            ids.insert(step.id.as_str()),
            "duplicate step ID {}",
            step.id.as_str()
        );
        assert_ne!(
            step.id.as_str(),
            step.name,
            "machine identity must be distinct from display text"
        );
        assert!(
            step.configuration_error().is_none(),
            "{} has an invalid qualification configuration: {:?}",
            step.name,
            step.evidence_policy
        );
    }
}

#[test]
fn gpu_qualification_steps_enable_required_hardware_mode_exactly_once() {
    const STRICT_GPU_STEPS: [&str; 9] = [
        "gpu.runtime-offscreen-render",
        "gpu.texture-readback",
        "gpu.ordered-compute-readback",
        "gpu.shell-viewport-model",
        "ui-linux.viewport-render",
        "ui-linux.viewport-resize",
        "ui-mac.native-editor-smoke",
        "ui-mac.viewport-render",
        "ui-mac.viewport-resize",
    ];
    let steps = all_steps();
    for id in STRICT_GPU_STEPS {
        let step = steps
            .iter()
            .find(|step| step.id.as_str() == id)
            .unwrap_or_else(|| panic!("missing strict GPU qualification step {id}"));
        assert_eq!(
            step.env
                .iter()
                .filter(|entry| **entry == ("ACACIA_REQUIRE_GPU", "1"))
                .count(),
            1,
            "{id} must fail instead of skip when GPU initialization is unavailable"
        );
    }
}

#[test]
fn every_cargo_test_step_declares_nontrivial_evidence() {
    for step in all_steps().into_iter().filter(|step| {
        step.program == "cargo" && step.args.first().copied() == Some("test")
    }) {
        assert!(
            !matches!(
                step.evidence_policy,
                EvidencePolicy::MaintenanceCommand
                    | EvidencePolicy::ArtifactInspection
            ),
            "{} ({}) can pass without qualified test or compile-only evidence",
            step.name,
            step.id.as_str()
        );
        if matches!(step.evidence_policy, EvidencePolicy::CompileOnly) {
            assert!(
                step.args.contains(&"--no-run"),
                "{} uses compile-only evidence without --no-run",
                step.name
            );
        }
    }
}

#[test]
fn fingerprints_and_plan_json_include_id_and_evidence_policy() {
    let step = Step::command(
        "test.plan-evidence",
        "human readable plan step",
        "cargo",
        vec!["test", "-p", "fixture-package", "--lib", "contract::"],
    )
    .with_evidence(qualified_libtest_policy(vec![
        "contract::proves_behavior",
    ]));
    let salt = step.fingerprint_salt();
    assert!(salt.contains("step_id=test.plan-evidence"));
    assert!(salt.contains("evidence=libtest-target:"));

    let options = VerifyOptions::parse_plan(vec!["fast".into(), "--json".into()]).unwrap();
    let plan = verify_plan_json(VerifyTier::Fast, &[step], &options);
    assert_eq!(plan["steps"][0]["id"], "test.plan-evidence");
    assert_eq!(
        plan["steps"][0]["evidencePolicy"]["kind"],
        "libtest-target"
    );
    assert_eq!(
        plan["steps"][0]["evidencePolicy"]["requiredTests"][0],
        "contract::proves_behavior"
    );
}

#[test]
fn cache_tool_identity_probes_the_invoked_tool_family() {
    let probe = |program: &std::ffi::OsStr, args: &[&str]| {
        format!("{} {args:?}", program.to_string_lossy())
    };
    let cargo = tool_identity_with(
        "cargo",
        Some(std::ffi::OsStr::new("/toolchain/rustc")),
        probe,
    );
    let dotnet = tool_identity_with("dotnet", None, probe);

    assert!(cargo.contains("invoked-program=\"cargo\""), "{cargo}");
    assert!(cargo.contains("cargo [\"-Vv\"]"), "{cargo}");
    assert!(cargo.contains("/toolchain/rustc [\"-vV\"]"), "{cargo}");
    assert!(dotnet.contains("invoked-program=\"dotnet\""), "{dotnet}");
    assert!(dotnet.contains("dotnet [\"--info\"]"), "{dotnet}");
    assert!(!dotnet.contains("rustc="), "{dotnet}");

    let dotnet_8 = tool_identity_with("dotnet", None, |_, _| "8.0".to_string());
    let dotnet_9 = tool_identity_with("dotnet", None, |_, _| "9.0".to_string());
    assert_ne!(
        dotnet_8, dotnet_9,
        "a tool version change must invalidate cache identity"
    );
}

#[test]
fn cache_identity_tracks_relevant_inherited_environment_only_when_not_overridden() {
    let variables = |pairs: &[(&str, &str)]| {
        pairs
            .iter()
            .map(|(key, value)| {
                (
                    std::ffi::OsString::from(key),
                    std::ffi::OsString::from(value),
                )
            })
            .collect::<Vec<_>>()
    };

    let rust_debug = inherited_environment_identity_from(
        "cargo",
        &[],
        variables(&[("RUSTFLAGS", "-Cdebug-assertions=yes")]),
    );
    let rust_release = inherited_environment_identity_from(
        "cargo",
        &[],
        variables(&[("RUSTFLAGS", "-Cdebug-assertions=no")]),
    );
    assert_ne!(rust_debug, rust_release);

    let dotnet_8 = inherited_environment_identity_from(
        "dotnet",
        &[],
        variables(&[("DOTNET_ROLL_FORWARD", "Major")]),
    );
    let dotnet_9 = inherited_environment_identity_from(
        "dotnet",
        &[],
        variables(&[("DOTNET_ROLL_FORWARD", "LatestMajor")]),
    );
    assert_ne!(dotnet_8, dotnet_9);

    let unrelated_a =
        inherited_environment_identity_from("cargo", &[], variables(&[("UNRELATED", "a")]));
    let unrelated_b =
        inherited_environment_identity_from("cargo", &[], variables(&[("UNRELATED", "b")]));
    assert_eq!(unrelated_a, unrelated_b);

    let fixed_feature_path_a = inherited_environment_identity_from(
        "cargo",
        &["ACACIA_ACCEPTANCE_FEATURES"],
        variables(&[("ACACIA_ACCEPTANCE_FEATURES", "/tmp/a")]),
    );
    let fixed_feature_path_b = inherited_environment_identity_from(
        "cargo",
        &["ACACIA_ACCEPTANCE_FEATURES"],
        variables(&[("ACACIA_ACCEPTANCE_FEATURES", "/tmp/b")]),
    );
    assert_eq!(
        fixed_feature_path_a, fixed_feature_path_b,
        "a verifier-owned environment binding replaces the ambient value"
    );
}
