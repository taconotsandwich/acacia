
use std::collections::BTreeMap;

use super::*;

#[test]
fn android_worker_mismatches_are_recorded_without_prequalification() {
    let observations = PlatformBuildObservations::Android {
        gradle_project: "changed Gradle bytes".to_owned(),
        runtime_library_machine: "ELF machine 62".to_owned(),
        runtime_library_provenance: "digest mismatch".to_owned(),
        staging_provenance: "staged data changed".to_owned(),
    };

    assert_eq!(
        project(
            ReviewedPlatformBuildScenario::Android,
            [
                ReviewedPlatformBuildAssertion::AndroidProject,
                ReviewedPlatformBuildAssertion::AndroidRuntime,
                ReviewedPlatformBuildAssertion::AndroidStaging,
            ],
            observations,
        ),
        BTreeMap::from([
            (
                "gradle-project.projection".to_owned(),
                ObservationValue::Text("changed Gradle bytes".to_owned()),
            ),
            (
                "runtime-library.machine".to_owned(),
                ObservationValue::Text("ELF machine 62".to_owned()),
            ),
            (
                "runtime-library.provenance".to_owned(),
                ObservationValue::Text("digest mismatch".to_owned()),
            ),
            (
                "staging.provenance".to_owned(),
                ObservationValue::Text("staged data changed".to_owned()),
            ),
        ])
    );
}

#[test]
fn web_worker_mismatches_and_nonzero_script_count_are_recorded() {
    let observations = PlatformBuildObservations::Web {
        wasm_export: "missing function export".to_owned(),
        javascript_runtime_call: "member is referenced but not called".to_owned(),
        bundle_projection: "manifest digest mismatch".to_owned(),
        managed_boot_script_count: 3,
    };

    assert_eq!(
        project(
            ReviewedPlatformBuildScenario::Web,
            [
                ReviewedPlatformBuildAssertion::WebAssemblyExport,
                ReviewedPlatformBuildAssertion::JavaScriptRuntimeCall,
                ReviewedPlatformBuildAssertion::WebBundle,
                ReviewedPlatformBuildAssertion::ManagedBootScripts,
            ],
            observations,
        ),
        BTreeMap::from([
            (
                "wasm.export".to_owned(),
                ObservationValue::Text("missing function export".to_owned()),
            ),
            (
                "javascript.runtime-call".to_owned(),
                ObservationValue::Text("member is referenced but not called".to_owned()),
            ),
            (
                "bundle.projection".to_owned(),
                ObservationValue::Text("manifest digest mismatch".to_owned()),
            ),
            (
                "managed-boot-script.count".to_owned(),
                ObservationValue::U64(3),
            ),
        ])
    );
}

fn project<const N: usize>(
    scenario: ReviewedPlatformBuildScenario,
    assertions: [ReviewedPlatformBuildAssertion; N],
    observations: PlatformBuildObservations,
) -> BTreeMap<String, ObservationValue> {
    assertions
        .into_iter()
        .flat_map(|assertion| {
            projected_observations(scenario, assertion, observations.clone()).unwrap()
        })
        .map(|(id, _, value)| (id.to_owned(), value))
        .collect()
}
