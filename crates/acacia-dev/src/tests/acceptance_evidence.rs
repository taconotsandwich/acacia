#[cfg(unix)]
mod acceptance_process_evidence_tests {
    use std::{fs, os::unix::fs::PermissionsExt as _};

    use acacia_acceptance::AutomatedEvidenceEnvelope;

    use super::{AcceptancePartition, EvidencePolicy, Step, StepOutcome, StepRunConfig, FIXTURE_TIMEOUT};

    const OUTPUT: &str = "target/acacia-dev/evidence/acceptance.ndjson";
    const SOURCE: &str = "acceptance-fixture.ndjson";
    const PASSED: &[u8] = include_bytes!(
        "../../../acacia-acceptance/tests/fixtures/evidence/automated-headless-passed.ndjson"
    );
    const FAILED: &[u8] = include_bytes!(
        "../../../acacia-acceptance/tests/fixtures/evidence/automated-headless-failed.ndjson"
    );
    const GPU: &[u8] = include_bytes!(
        "../../../acacia-acceptance/tests/fixtures/evidence/automated-gpu-passed.ndjson"
    );
    const PASSED_MARKER: &str = "ACACIA_ACCEPTANCE_FINAL_V1 selected=1 passed=1 failed=0 unavailable=0 skipped=0 disputed=0 run_failures=0 binding=sha256:86580adec772060aba4c8b319d8dec74be93c3fdc17714a709dac014021bdbce";
    const FAILED_MARKER: &str = "ACACIA_ACCEPTANCE_FINAL_V1 selected=1 passed=0 failed=1 unavailable=0 skipped=0 disputed=0 run_failures=0 binding=sha256:2ada9a34c8a4b5679af3bceeceb6b7bfba4f66f5f01379cf04eee19fc8dfd702";
    const GPU_MARKER: &str = "ACACIA_ACCEPTANCE_FINAL_V1 selected=1 passed=1 failed=0 unavailable=0 skipped=0 disputed=0 run_failures=0 binding=sha256:c15e0a7b78425ffe8de11010c5c69c512618cdf5fd007e97d5ead57ec8f598e4";
    const FAKE_CARGO: &str = "\
#!/bin/sh
if [ \"$#\" -ne 5 ] || [ \"$1\" != \"test\" ] || [ \"$2\" != \"-p\" ] || [ \"$3\" != \"acacia-acceptance\" ] || [ \"$4\" != \"--test\" ] || [ \"$5\" != \"acceptance\" ]; then
    exit 64
fi
printf '     Running tests/acceptance.rs (%s)\\n' \"$ACACIA_ACCEPTANCE_RUNNER\" >&2
/bin/cp \"$ACACIA_ACCEPTANCE_FIXTURE\" \"$ACACIA_ACCEPTANCE_EVIDENCE\"
printf '%s\\n' \"$ACACIA_ACCEPTANCE_MARKER\"
exit \"$ACACIA_ACCEPTANCE_EXIT\"
";

    const HOST_RUNNER: &str = "target/debug/deps/acceptance-0123456789abcdef";

    struct ProcessCase {
        fixture: &'static [u8],
        marker: &'static str,
        exit: &'static str,
    }

    fn run_case(
        case: &ProcessCase,
        stale: Option<&[u8]>,
        partition: AcceptancePartition,
    ) -> (StepOutcome, Option<String>, Vec<u8>) {
        run_case_announcing(case, stale, partition, HOST_RUNNER)
    }

    fn run_case_announcing(
        case: &ProcessCase,
        stale: Option<&[u8]>,
        partition: AcceptancePartition,
        runner: &'static str,
    ) -> (StepOutcome, Option<String>, Vec<u8>) {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join(SOURCE), case.fixture).unwrap();
        fs::write(root.path().join("cargo"), FAKE_CARGO).unwrap();
        let mut permissions = fs::metadata(root.path().join("cargo"))
            .unwrap()
            .permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(root.path().join("cargo"), permissions).unwrap();
        if let Some(stale) = stale {
            let output = root.path().join(OUTPUT);
            fs::create_dir_all(output.parent().unwrap()).unwrap();
            fs::write(output, stale).unwrap();
        }

        let step = Step::command(
            "fixture.acceptance-process",
            "canonical acceptance process fixture",
            "cargo",
            vec!["test", "-p", "acacia-acceptance", "--test", "acceptance"],
        )
        .with_evidence(EvidencePolicy::acceptance_artifact(
            OUTPUT,
            partition,
        ))
        .with_env("PATH", ".")
        .with_env("ACACIA_ACCEPTANCE_MARKER", case.marker)
        .with_env("ACACIA_ACCEPTANCE_EXIT", case.exit)
        .with_env("ACACIA_ACCEPTANCE_RUNNER", runner)
        .with_workspace_env("CARGO_TARGET_DIR", "target")
        .with_workspace_env("ACACIA_ACCEPTANCE_FIXTURE", SOURCE)
        .with_workspace_env("ACACIA_ACCEPTANCE_EVIDENCE", OUTPUT)
        .producing_workspace_evidence(OUTPUT);
        let report = step
            .run(
                root.path(),
                &StepRunConfig {
                    index: 0,
                    timeout: FIXTURE_TIMEOUT,
                    log_dir: Some(root.path()),
                },
            )
            .unwrap();
        let output = fs::read(root.path().join(OUTPUT)).unwrap();
        (report.outcome, report.evidence, output)
    }

    #[test]
    fn copied_canonical_documents_cannot_bypass_live_qualification() {
        for case in [
            ProcessCase {
                fixture: PASSED,
                marker: PASSED_MARKER,
                exit: "0",
            },
            ProcessCase {
                fixture: FAILED,
                marker: FAILED_MARKER,
                exit: "7",
            },
        ] {
            let (outcome, evidence, output) =
                run_case(&case, None, AcceptancePartition::Headless);
            let StepOutcome::Failed(reason) = outcome else {
                panic!("copied canonical evidence must fail live qualification");
            };
            assert!(reason.contains("failed live qualification"), "{reason}");
            assert!(evidence.is_none());
            assert_eq!(output, case.fixture);
        }
    }

    #[test]
    fn an_acceptance_runner_outside_the_host_tree_cannot_qualify() {
        let passed = ProcessCase {
            fixture: PASSED,
            marker: PASSED_MARKER,
            exit: "0",
        };
        let (outcome, evidence, _) = run_case_announcing(
            &passed,
            None,
            AcceptancePartition::Headless,
            "target/aarch64-apple-darwin/debug/deps/acceptance-0123456789abcdef",
        );

        let StepOutcome::Failed(reason) = outcome else {
            panic!("an acceptance runner built for an explicit target must fail");
        };
        assert!(reason.contains("was not built for the host"), "{reason}");
        assert!(evidence.is_none());
    }

    #[test]
    fn stale_evidence_is_replaced_before_live_qualification() {
        let failed = ProcessCase {
            fixture: FAILED,
            marker: FAILED_MARKER,
            exit: "7",
        };
        let (outcome, evidence, output) =
            run_case(&failed, Some(PASSED), AcceptancePartition::Headless);

        let StepOutcome::Failed(reason) = outcome else {
            panic!("copied canonical evidence must fail live qualification");
        };
        assert!(reason.contains("failed live qualification"), "{reason}");
        assert!(evidence.is_none());
        assert_eq!(output, FAILED);
    }

    #[test]
    fn canonical_acceptance_process_rejects_a_valid_wrong_target_document() {
        let wrong_target = ProcessCase {
            fixture: GPU,
            marker: GPU_MARKER,
            exit: "0",
        };
        let (outcome, evidence, output) =
            run_case(&wrong_target, None, AcceptancePartition::Headless);

        let StepOutcome::Failed(reason) = outcome else {
            panic!("a canonical GPU document cannot qualify the headless step");
        };
        assert!(reason.contains("expected automated/headless"), "{reason}");
        assert!(evidence.is_none());
        assert_eq!(output, GPU);
    }

    #[test]
    fn canonical_acceptance_process_uses_its_declared_partition() {
        let gpu = ProcessCase {
            fixture: GPU,
            marker: GPU_MARKER,
            exit: "0",
        };
        let (outcome, evidence, output) = run_case(&gpu, None, AcceptancePartition::Gpu);

        let StepOutcome::Failed(reason) = outcome else {
            panic!("copied canonical GPU evidence must still fail live qualification");
        };
        assert!(reason.contains("failed live qualification"), "{reason}");
        assert!(!reason.contains("expected automated/"), "{reason}");
        assert!(evidence.is_none());
        assert_eq!(output, GPU);
    }

    #[test]
    fn checked_in_markers_are_computed_from_the_exact_fixture_bytes() {
        for (bytes, marker) in [
            (PASSED, PASSED_MARKER),
            (FAILED, FAILED_MARKER),
            (GPU, GPU_MARKER),
        ] {
            assert_eq!(AutomatedEvidenceEnvelope::parse(bytes).unwrap().marker(), marker);
        }
    }
}
