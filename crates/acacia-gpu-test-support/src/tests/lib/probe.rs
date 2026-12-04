//! Tests that call the probe helpers, and so a real GPU through
//! `linked_gpu`: `gpu.gpu-test-support-library` runs them with
//! `ACACIA_REQUIRE_GPU=1`, and each one holds in either mode.

use super::*;

#[test]
fn successful_action_preserves_its_value() {
    let result: Result<_, GpuProbeFailure> = Ok(vec![3, 7, 11]);
    assert_eq!(gpu_action_or_skip(result), Some(vec![3, 7, 11]));
}

#[test]
fn failed_harness_probe_is_cached_and_exposes_evidence() {
    static HARNESS: GpuTestHarness = GpuTestHarness::new();
    assert!(HARNESS.evidence().is_none());
    for _ in 0..2 {
        let result = std::panic::catch_unwind(|| {
            HARNESS.get_or_probe(|| {
                assert!(HARNESS.evidence().is_none());
                Err(GpuError::InvalidBackend("injected harness failure".to_owned()))
            })
        });
        match gpu_requirement() {
            GpuRequirement::Optional => assert!(result.unwrap().is_none()),
            GpuRequirement::Required => assert!(result.is_err()),
        }
        let Some(GpuProbeEvidence::Unavailable(failure)) = HARNESS.evidence() else {
            panic!("a failed probe must retain its failure evidence");
        };
        assert!(failure.evidence_line().contains("injected harness failure"));
    }
}

#[test]
fn failed_harness_probe_reports_once() {
    let stderr = test_stderr("tests::probe::failed_harness_probe_is_cached_and_exposes_evidence");
    let evidence: Vec<_> = stderr.lines().filter(|line| line.starts_with("gpu_probe ")).collect();
    assert_eq!(evidence.len(), 1, "{stderr}");
    assert!(evidence[0].contains("injected harness failure"), "{stderr}");
}

#[test]
fn failed_gpu_result_obeys_the_requirement() {
    let result =
        std::panic::catch_unwind(|| gpu_or_skip(Err(GpuError::InvalidBackend("injected result failure".to_owned()))));
    match gpu_requirement() {
        GpuRequirement::Optional => assert!(result.unwrap().is_none()),
        GpuRequirement::Required => assert!(result.is_err()),
    }
}

#[test]
fn failed_gpu_result_reports_its_cause() {
    let stderr = test_stderr("tests::probe::failed_gpu_result_obeys_the_requirement");
    assert!(stderr.contains("injected result failure"), "{stderr}");
}

#[test]
fn linked_probe_retains_evidence_for_its_outcome() {
    let result = std::panic::catch_unwind(linked_gpu);
    match linked_gpu_evidence().expect("the linked probe must retain evidence") {
        GpuProbeEvidence::Available(facts) => {
            let device = result.unwrap().expect("an available probe returns its device");
            assert_eq!(facts.evidence_line(), GpuFacts::from_device(&device).evidence_line());
        }
        GpuProbeEvidence::Unavailable(failure) => {
            assert!(failure.evidence_line().contains("outcome=unavailable"));
            match gpu_requirement() {
                GpuRequirement::Optional => assert!(result.unwrap().is_none()),
                GpuRequirement::Required => assert!(result.is_err()),
            }
        }
    }
}

#[test]
#[should_panic]
fn project_helper_rejects_a_file_as_the_project_directory() {
    play_project_on_linked_gpu(&std::env::current_exe().unwrap());
}

fn test_stderr(name: &str) -> String {
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name, "--nocapture"])
        .output()
        .unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success(), "{stderr}");
    assert!(String::from_utf8(output.stdout).unwrap().contains("1 passed"));
    stderr
}
