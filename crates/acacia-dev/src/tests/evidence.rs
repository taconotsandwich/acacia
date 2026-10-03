fn qualified_libtest_policy() -> EvidencePolicy {
    EvidencePolicy::libtest(
        LibtestSelection::new(Some("contract::"), false, false),
        vec![
            LibtestSuite::new("fixture-package", CargoTestTarget::Lib)
                ,
        ],
    )
}

fn successful_libtest_output() -> &'static str {
    "running 1 test\n\
     test contract::proves_behavior ... ok\n\n\
     test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s\n"
}

fn libtest_target_announcement() -> &'static str {
    "Running unittests src/lib.rs (target/debug/deps/fixture_package-deadbeef)\n"
}

fn two_suite_libtest_policy() -> EvidencePolicy {
    EvidencePolicy::libtest(
        LibtestSelection::new(None, false, false),
        vec![
            LibtestSuite::new(
                "fixture-package",
                CargoTestTarget::Lib)
            ,
            LibtestSuite::new(
                "fixture-package",
                CargoTestTarget::IntegrationTest("contract"))
            ,
        ],
    )
}

fn two_suite_announcements() -> &'static str {
    "Running unittests src/lib.rs (target/debug/deps/fixture_package-deadbeef)\n\
     Running tests/contract.rs (target/debug/deps/contract-cafebabe)\n"
}

#[test]
fn libtest_evidence_qualifies_an_executed_suite() {
    let detail = qualified_libtest_policy()
        .qualify(
            Some(successful_libtest_output()),
            Some(libtest_target_announcement()),
            0,
            0,
        )
        .unwrap();

    assert!(detail.contains("1 executed tests"));
    assert!(detail.contains("1 libtest suite"));
}

#[test]
fn libtest_evidence_qualifies_status_split_by_nested_process_output() {
    let output = "running 1 test\n\
                  test contract::proves_behavior ...   Determining projects to restore...\n\
                    Fixture -> target/Fixture.dll\n\
                  Build succeeded.\n\
                  ok\n\
                  test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s\n";
    let detail = qualified_libtest_policy()
        .qualify(Some(output), Some(libtest_target_announcement()), 0, 0)
        .unwrap();

    assert!(detail.contains("1 executed tests"), "{detail}");
}

#[test]
fn libtest_evidence_rejects_unterminated_nested_process_status() {
    let output = "running 1 test\n\
                  test contract::proves_behavior ... nested output\n\
                  test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s\n";
    let error = qualified_libtest_policy()
        .qualify(Some(output), Some(libtest_target_announcement()), 0, 0)
        .unwrap_err();

    assert!(
        error.contains("running count has no result summary"),
        "{error}"
    );
}

#[test]
fn libtest_evidence_accepts_windows_cargo_target_announcements() {
    let announcement = "Running unittests src\\lib.rs \
        (target\\debug\\deps\\fixture_package-deadbeef.exe)\n";
    let detail = qualified_libtest_policy()
        .qualify(Some(successful_libtest_output()), Some(announcement), 0, 0)
        .unwrap();

    assert!(detail.contains("1 executed tests"), "{detail}");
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
        "running 1 test\n\
         test contract::proves_behavior ... ok\n\
         test result: ok. 1 passed; 0 failed; 0 ignored; 1 measured; 0 filtered out; finished in 0.00s\n",
    ] {
        assert!(
            qualified_libtest_policy()
                .qualify(Some(output), Some(libtest_target_announcement()), 0, 0)
                .is_err(),
            "malformed output qualified:\n{output}"
        );
    }
}

#[test]
fn libtest_evidence_rejects_missing_extra_and_duplicate_target_announcements() {
    for announcement in [
        "",
        "Running unittests src/lib.rs (target/debug/deps/fixture_package-deadbeef)\n\
         Running tests/extra.rs (target/debug/deps/extra-cafebabe)\n",
        "Running unittests src/lib.rs (target/debug/deps/fixture_package-deadbeef)\n\
         Running unittests src/lib.rs (target/debug/deps/fixture_package-deadbeef)\n",
        "Running unittests src/lib.rs (target/debug/deps/substituted-deadbeef)\n",
    ] {
        assert!(
            qualified_libtest_policy()
                .qualify(Some(successful_libtest_output()), Some(announcement), 0, 0)
                .is_err(),
            "invalid target announcements qualified:\n{announcement}"
        );
    }
}

#[test]
fn libtest_evidence_rejects_duplicate_discovered_names() {
    let output = "running 2 tests\n\
                  test contract::proves_behavior ... ok\n\
                  test contract::proves_behavior ... ok\n\
                  test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n";
    let error = qualified_libtest_policy()
        .qualify(Some(output), Some(libtest_target_announcement()), 0, 0)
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

    let detail = two_suite_libtest_policy()
        .qualify(Some(output), Some(two_suite_announcements()), 0, 0)
        .unwrap();
    assert!(detail.contains("2 executed tests"), "{detail}");
    assert!(detail.contains("2 libtest suites"), "{detail}");

    let substituted_runner =
        "Running unittests src/lib.rs (target/debug/deps/fixture_package-deadbeef)\n\
         Running tests/contract.rs (target/debug/deps/substituted-cafebabe)\n";
    let error = two_suite_libtest_policy()
        .qualify(Some(output), Some(substituted_runner), 0, 0)
        .unwrap_err();
    assert!(error.contains("target identity mismatch"), "{error}");
}

#[test]
fn libtest_evidence_accounts_for_every_suite_status_line() {
    let output = "running 0 tests\n\
                  test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 0.00s\n\
                  running 1 test\n\
                  test contract::proves_behavior ... ok\n\
                  test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n";

    let detail = EvidencePolicy::libtest(
        LibtestSelection::new(Some("contract::proves_behavior"), false, false),
        vec![
            LibtestSuite::new("fixture-package", CargoTestTarget::Lib)
                ,
            LibtestSuite::new(
                "fixture-package",
                CargoTestTarget::IntegrationTest("contract"))
            ,
        ],
    )
    .qualify(Some(output), Some(two_suite_announcements()), 0, 0)
    .unwrap();
    assert!(detail.contains("2 libtest suites"), "{detail}");
}

#[test]
fn acceptance_policy_requires_its_one_canonical_evidence_artifact() {
    let policy =
        EvidencePolicy::acceptance_artifact("acceptance.ndjson", AcceptancePartition::Headless);
    let missing = policy.evidence_artifact_path_error(&[]).unwrap();
    assert!(missing.contains("acceptance.ndjson"), "{missing}");
    let wrong = policy
        .evidence_artifact_path_error(&["other.ndjson"])
        .unwrap();
    assert!(wrong.contains("other.ndjson"), "{wrong}");
    assert!(policy
        .evidence_artifact_path_error(&["acceptance.ndjson"])
        .is_none());
}

#[test]
fn acceptance_artifact_policy_requires_the_exact_runner_command() {
    let policy =
        EvidencePolicy::acceptance_artifact("acceptance.ndjson", AcceptancePartition::Headless);
    assert!(policy
        .configuration_error(
            "cargo",
            &["test", "-p", "acacia-acceptance", "--test", "acceptance"],
            0,
            0,
        )
        .is_none());
    for (program, args) in [
        (
            "cargo",
            vec!["t", "-p", "acacia-acceptance", "--test", "acceptance"],
        ),
        (
            "cargo",
            vec!["test", "-p", "acacia-acceptance", "--test", "other"],
        ),
        (
            "other",
            vec!["test", "-p", "acacia-acceptance", "--test", "acceptance"],
        ),
    ] {
        assert!(
            policy.configuration_error(program, &args, 0, 0).is_some(),
            "acceptance artifact policy accepted {program} {args:?}"
        );
    }
}

#[test]
fn libtest_policy_filter_must_be_a_real_positional_filter() {
    let policy = EvidencePolicy::libtest(
        LibtestSelection::new(Some("contract"), false, false),
        vec![LibtestSuite::new(
            "fixture-package",
            CargoTestTarget::IntegrationTest("contract"))
        ],
    );
    let error = policy
        .configuration_error(
            "cargo",
            &["test", "-p", "fixture-package", "--test", "contract"],
            0,
            0,
        )
        .unwrap();

    assert!(error.contains("does not exactly match"), "{error}");
}

#[test]
fn cache_identity_includes_the_evidence_policy() {
    let temp = tempfile::tempdir().unwrap();
    let mut cache = StepCache::load(temp.path());
    let maintenance = Step::command("test.same-id", "maintenance producer", "true", vec![]);
    let first = run_or_reuse_step(
        &maintenance,
        temp.path(),
        &StepRunConfig {
            index: 0,
            timeout: FIXTURE_TIMEOUT,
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

    std::fs::write(temp.path().join("qualified-artifact"), b"evidence").unwrap();
    let inspection = Step::command(
        "test.same-id",
        "qualified artifact inspection",
        "grep",
        vec!["-q", "-a", "evidence", "qualified-artifact"],
    )
    .with_artifact_evidence()
    .requiring_workspace_artifact("qualified-artifact");
    let second = run_or_reuse_step(
        &inspection,
        temp.path(),
        &StepRunConfig {
            index: 1,
            timeout: FIXTURE_TIMEOUT,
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
    assert!(
        second
            .evidence_policy
            .starts_with("artifact-inspection:program="),
        "{}",
        second.evidence_policy
    );
    assert!(second.evidence.unwrap().contains("inspected 1"));
    let serialized = std::fs::read_to_string(cache_path).unwrap();
    assert!(serialized.contains("\"step_id\":\"test.same-id\""));
    assert!(serialized.contains("\"evidence_policy\":\"artifact-inspection:"));
}

#[test]
fn gpu_qualification_steps_enable_required_hardware_mode_exactly_once() {
    const STRICT_GPU_STEPS: [&str; 11] = [
        "gpu.runtime-offscreen-render",
        "gpu.texture-readback",
        "gpu.ordered-compute-readback",
        "gpu.shell-viewport-model",
        "gpu.host-viewport-model",
        "gpu.shell-viewport-presentation",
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
fn fingerprints_and_plan_json_include_id_and_evidence_policy() {
    let step_with_args = |args: Vec<&'static str>| {
        Step::command(
            "test.plan-evidence",
            "human readable plan step",
            "cargo",
            args,
        )
        .with_evidence(EvidencePolicy::libtest(
            LibtestSelection::new(Some("contract::"), false, false),
            vec![LibtestSuite::new(
                "fixture-package",
                CargoTestTarget::Lib
            )
            ],
        ))
    };
    let step_with_evidence =
        || step_with_args(vec!["test", "-p", "fixture-package", "--lib", "contract::"]);
    let step = step_with_evidence();
    assert_eq!(step.removed_env, ["CARGO_BUILD_TARGET"]);
    assert!(
        !step.env.iter().any(|(name, _)| *name == "CARGO_BUILD_TARGET"),
        "host test evidence must build into the host artifact tree"
    );
    assert_eq!(step.configuration_error(), None);
    for overridden in [
        step_with_evidence().with_env("CARGO_BUILD_TARGET", "substituted-target"),
        step_with_evidence().with_env("cargo_build_target", "substituted-target"),
        step_with_evidence().with_workspace_env("CARGO_BUILD_TARGET", "substituted-target"),
    ] {
        assert!(
            overridden.configuration_error().is_some(),
            "a later environment override must not move the tests out of the host tree"
        );
    }
    for target in [
        vec!["test", "--target", "x86_64-unknown-linux-gnu", "-p", "fixture-package", "--lib", "contract::"],
        vec!["test", "--target=x86_64-unknown-linux-gnu", "-p", "fixture-package", "--lib", "contract::"],
    ] {
        let reason = step_with_args(target).configuration_error().unwrap();
        assert!(reason.contains("explicit --target"), "{reason}");
    }
    let salt = step.fingerprint_salt(step.timeout);
    assert!(salt.contains("step_id=test.plan-evidence"));
    assert!(salt.contains("evidence=libtest-target:"));
    let options = VerifyOptions::parse_plan(vec!["fast".into(), "--json".into()]).unwrap();
    let plan = verify_plan_json(VerifyTier::Fast, &[step], &options);
    assert_eq!(plan["steps"][0]["id"], "test.plan-evidence");
    assert_eq!(plan["steps"][0]["evidencePolicy"]["kind"], "libtest-target");
    assert_eq!(
        plan["steps"][0]["evidencePolicy"]["selection"]["filter"],
        "contract::"
    );
    assert_eq!(
        plan["steps"][0]["evidencePolicy"]["selection"]["exact"],
        false
    );
    assert_eq!(
        plan["steps"][0]["evidencePolicy"]["selection"]["includeIgnored"],
        false
    );
    assert_eq!(
        plan["steps"][0]["evidencePolicy"]["expectation"],
        "executing"
    );
    assert_eq!(
        plan["steps"][0]["evidencePolicy"]["requiredSuites"][0]["target"]["kind"],
        "lib"
    );
    assert_eq!(
        plan["steps"][0]["evidencePolicy"]["requiredSuites"][0]["expectations"]
            [current_host_triple().unwrap()]["applicable"],
        true
    );
}
