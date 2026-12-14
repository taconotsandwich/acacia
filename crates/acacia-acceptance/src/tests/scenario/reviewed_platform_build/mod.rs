use super::*;

#[test]
fn android_worker_mismatches_are_rejected_without_truncating_details() {
    let observations = PlatformBuildObservations::Android {
        gradle_project: "changed Gradle bytes".to_owned(),
        runtime_library_machine: "ELF machine 62".to_owned(),
        runtime_library_provenance: "digest mismatch".to_owned(),
        staging_provenance: "staged data changed".to_owned(),
    };

    for (assertion, label, detail) in [
        (
            ReviewedPlatformBuildAssertion::AndroidProject,
            "gradle-project.projection",
            "changed Gradle bytes",
        ),
        (
            ReviewedPlatformBuildAssertion::AndroidRuntime,
            "runtime-library.machine",
            "ELF machine 62",
        ),
        (
            ReviewedPlatformBuildAssertion::AndroidStaging,
            "staging.provenance",
            "staged data changed",
        ),
    ] {
        let error = verify_observations(ReviewedPlatformBuildScenario::Android, assertion, observations.clone())
            .expect_err("mismatching Android observation must fail");
        assert!(error.contains(label), "{error}");
        assert!(error.contains(detail), "{error}");
    }
}

#[test]
fn web_worker_mismatches_and_nonzero_script_count_are_rejected() {
    let observations = PlatformBuildObservations::Web {
        wasm_export: "missing function export".to_owned(),
        javascript_runtime_call: "member is referenced but not called".to_owned(),
        bundle_projection: "manifest digest mismatch".to_owned(),
        managed_boot_script_count: 3,
    };

    for (assertion, detail) in [
        (
            ReviewedPlatformBuildAssertion::WebAssemblyExport,
            "missing function export",
        ),
        (
            ReviewedPlatformBuildAssertion::JavaScriptRuntimeCall,
            "member is referenced but not called",
        ),
        (ReviewedPlatformBuildAssertion::WebBundle, "manifest digest mismatch"),
        (
            ReviewedPlatformBuildAssertion::ManagedBootScripts,
            "expected 0 managed boot scripts, observed 3",
        ),
    ] {
        let error = verify_observations(ReviewedPlatformBuildScenario::Web, assertion, observations.clone())
            .expect_err("mismatching Web observation must fail");
        assert!(error.contains(detail), "{error}");
    }
}
