pub(in crate::scenario) mod process;
mod wasm_bindgen_host;
pub(in crate::scenario) mod worker_host;

use std::collections::BTreeSet;

pub(in crate::scenario) use super::reviewed_cli::{artifact, inventory};
use crate::{
    AcceptanceWorld, FixtureSourceKind, FixtureWorkspace, ObservationId, ObservationUnit,
    ObservationValue, ObservedObservation,
};
pub(in crate::scenario) use artifact::{
    PlatformBuildArtifact, PlatformBuildCase, PlatformBuildObservations,
};
pub(in crate::scenario) use process::PlatformBuildWorkerOwnership;

pub(in crate::scenario) const RESULT_FILE: &str = "platform-build-result.json";
pub(in crate::scenario) const RESULT_LIMIT: u64 = 512 * 1024;
pub(in crate::scenario) const WORKER_ROOT_ENV: &str = "ACACIA_ACCEPTANCE_PLATFORM_BUILD_ROOT";
pub(in crate::scenario) const WORKER_RESULT_ENV: &str = "ACACIA_ACCEPTANCE_PLATFORM_BUILD_RESULT";

const FIXTURE_NAME: &str = "c11_platform_build";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ReviewedPlatformBuildScenario {
    Android,
    Web,
}

impl ReviewedPlatformBuildScenario {
    fn from_world(world: &AcceptanceWorld) -> Result<Self, String> {
        match world.scope.plan().scenario_id().as_str() {
            "build-android-staging-001" => Ok(Self::Android),
            "build-web-export-001" => Ok(Self::Web),
            other => Err(format!(
                "reviewed platform-build binding does not own scenario `{other}`"
            )),
        }
    }

    const fn case(self) -> PlatformBuildCase {
        match self {
            Self::Android => PlatformBuildCase::AndroidRelease,
            Self::Web => PlatformBuildCase::WebRelease,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReviewedPlatformBuildAssertion {
    AndroidProject,
    AndroidRuntime,
    AndroidStaging,
    WebAssemblyExport,
    JavaScriptRuntimeCall,
    WebBundle,
    ManagedBootScripts,
}

#[derive(Debug, Default)]
pub(crate) struct ReviewedPlatformBuildDriver {
    scenario: Option<ReviewedPlatformBuildScenario>,
    artifact: Option<PlatformBuildArtifact>,
    recorded: BTreeSet<String>,
}

impl AcceptanceWorld {
    pub fn prepare_reviewed_platform_build(&mut self) -> Result<(), String> {
        if self.reviewed_platform_build.scenario.is_some() {
            return Err("reviewed platform-build Given executed more than once".to_owned());
        }
        let scenario = ReviewedPlatformBuildScenario::from_world(self)?;
        let identity = self
            .scope
            .fixture_identity(FixtureSourceKind::Local, FIXTURE_NAME)?
            .clone();
        let workspace =
            FixtureWorkspace::copy_from_identity(&identity).map_err(|error| error.to_string())?;
        self.scope.install_fixture(workspace)?;
        self.reviewed_platform_build.scenario = Some(scenario);
        Ok(())
    }

    pub fn execute_reviewed_platform_build(&mut self) -> Result<(), String> {
        let scenario = self
            .reviewed_platform_build
            .scenario
            .ok_or_else(|| "reviewed platform-build When ran before Given".to_owned())?;
        if self.reviewed_platform_build.artifact.is_some() {
            return Err("reviewed platform-build When executed more than once".to_owned());
        }
        let artifact = process::execute(&mut self.scope, scenario.case())?;
        self.reviewed_platform_build.artifact = Some(artifact);
        Ok(())
    }

    pub fn record_reviewed_platform_build(
        &mut self,
        assertion: ReviewedPlatformBuildAssertion,
    ) -> Result<(), String> {
        let scenario = self
            .reviewed_platform_build
            .scenario
            .ok_or_else(|| "reviewed platform-build Then ran before Given".to_owned())?;
        let observations = self
            .reviewed_platform_build
            .artifact
            .as_ref()
            .ok_or_else(|| "reviewed platform-build Then ran before When".to_owned())?
            .observations()?
            .clone();
        let projected = projected_observations(scenario, assertion, observations)?;
        for (id, unit, value) in projected {
            if !self.reviewed_platform_build.recorded.insert(id.to_owned()) {
                return Err(format!(
                    "reviewed platform-build observation `{id}` was recorded more than once"
                ));
            }
            self.scope.record_observation(ObservedObservation::new(
                ObservationId::parse(id).map_err(|error| error.to_string())?,
                unit,
                value,
            ))?;
        }
        Ok(())
    }
}

fn projected_observations(
    scenario: ReviewedPlatformBuildScenario,
    assertion: ReviewedPlatformBuildAssertion,
    observations: PlatformBuildObservations,
) -> Result<Vec<(&'static str, ObservationUnit, ObservationValue)>, String> {
    match (scenario, assertion, observations) {
        (
            ReviewedPlatformBuildScenario::Android,
            ReviewedPlatformBuildAssertion::AndroidProject,
            PlatformBuildObservations::Android { gradle_project, .. },
        ) => Ok(vec![text("gradle-project.projection", gradle_project)]),
        (
            ReviewedPlatformBuildScenario::Android,
            ReviewedPlatformBuildAssertion::AndroidRuntime,
            PlatformBuildObservations::Android {
                runtime_library_machine,
                runtime_library_provenance,
                ..
            },
        ) => Ok(vec![
            text("runtime-library.machine", runtime_library_machine),
            text("runtime-library.provenance", runtime_library_provenance),
        ]),
        (
            ReviewedPlatformBuildScenario::Android,
            ReviewedPlatformBuildAssertion::AndroidStaging,
            PlatformBuildObservations::Android {
                staging_provenance, ..
            },
        ) => Ok(vec![text("staging.provenance", staging_provenance)]),
        (
            ReviewedPlatformBuildScenario::Web,
            ReviewedPlatformBuildAssertion::WebAssemblyExport,
            PlatformBuildObservations::Web { wasm_export, .. },
        ) => Ok(vec![text("wasm.export", wasm_export)]),
        (
            ReviewedPlatformBuildScenario::Web,
            ReviewedPlatformBuildAssertion::JavaScriptRuntimeCall,
            PlatformBuildObservations::Web {
                javascript_runtime_call,
                ..
            },
        ) => Ok(vec![text(
            "javascript.runtime-call",
            javascript_runtime_call,
        )]),
        (
            ReviewedPlatformBuildScenario::Web,
            ReviewedPlatformBuildAssertion::WebBundle,
            PlatformBuildObservations::Web {
                bundle_projection, ..
            },
        ) => Ok(vec![text("bundle.projection", bundle_projection)]),
        (
            ReviewedPlatformBuildScenario::Web,
            ReviewedPlatformBuildAssertion::ManagedBootScripts,
            PlatformBuildObservations::Web {
                managed_boot_script_count,
                ..
            },
        ) => Ok(vec![(
            "managed-boot-script.count",
            ObservationUnit::Count,
            ObservationValue::U64(managed_boot_script_count),
        )]),
        (scenario, assertion, observations) => Err(format!(
            "reviewed platform-build assertion {assertion:?} does not match {scenario:?} \
             observations {observations:?}"
        )),
    }
}

fn text(id: &'static str, value: String) -> (&'static str, ObservationUnit, ObservationValue) {
    (id, ObservationUnit::Unitless, ObservationValue::Text(value))
}

#[cfg(test)]
mod tests {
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
}
