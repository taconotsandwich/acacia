pub(in crate::scenario) mod process;
mod wasm_bindgen_host;
pub(in crate::scenario) mod worker_host;

use std::collections::BTreeSet;

pub(in crate::scenario) use super::reviewed_cli::{artifact, inventory};
use crate::{AcceptanceWorld, FixtureSourceKind, FixtureWorkspace};
pub(in crate::scenario) use artifact::{PlatformBuildArtifact, PlatformBuildCase, PlatformBuildObservations};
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

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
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
    recorded: BTreeSet<ReviewedPlatformBuildAssertion>,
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
        let workspace = FixtureWorkspace::copy_from_identity(&identity).map_err(|error| error.to_string())?;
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

    pub fn record_reviewed_platform_build(&mut self, assertion: ReviewedPlatformBuildAssertion) -> Result<(), String> {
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
        if !self.reviewed_platform_build.recorded.insert(assertion) {
            return Err(format!(
                "reviewed platform-build assertion {assertion:?} was verified more than once"
            ));
        }
        verify_observations(scenario, assertion, observations)
    }
}

fn verify_observations(
    scenario: ReviewedPlatformBuildScenario,
    assertion: ReviewedPlatformBuildAssertion,
    observations: PlatformBuildObservations,
) -> Result<(), String> {
    match (scenario, assertion, observations) {
        (
            ReviewedPlatformBuildScenario::Android,
            ReviewedPlatformBuildAssertion::AndroidProject,
            PlatformBuildObservations::Android { gradle_project, .. },
        ) => expect_str(
            "gradle-project.projection",
            &gradle_project,
            "the required settings, manifest entries, sources, and assets",
        ),
        (
            ReviewedPlatformBuildScenario::Android,
            ReviewedPlatformBuildAssertion::AndroidRuntime,
            PlatformBuildObservations::Android {
                runtime_library_machine,
                runtime_library_provenance,
                ..
            },
        ) => {
            expect_str(
                "runtime-library.machine",
                &runtime_library_machine,
                "AArch64 in arm64-v8a/libacacia_runtime.so",
            )?;
            expect_str(
                "runtime-library.provenance",
                &runtime_library_provenance,
                "the independently inspected retained producer artifact",
            )
        }
        (
            ReviewedPlatformBuildScenario::Android,
            ReviewedPlatformBuildAssertion::AndroidStaging,
            PlatformBuildObservations::Android { staging_provenance, .. },
        ) => expect_str(
            "staging.provenance",
            &staging_provenance,
            concat!(
                "every producer-derived staged runtime, data, and script file length and digest ",
                "equals its retained producer artifact",
            ),
        ),
        (
            ReviewedPlatformBuildScenario::Web,
            ReviewedPlatformBuildAssertion::WebAssemblyExport,
            PlatformBuildObservations::Web { wasm_export, .. },
        ) => expect_str(
            "wasm.export",
            &wasm_export,
            "the real artifact exports acacia_runtime_run_web as a function",
        ),
        (
            ReviewedPlatformBuildScenario::Web,
            ReviewedPlatformBuildAssertion::JavaScriptRuntimeCall,
            PlatformBuildObservations::Web {
                javascript_runtime_call,
                ..
            },
        ) => expect_str(
            "javascript.runtime-call",
            &javascript_runtime_call,
            "a directly exported function body calls the exact WebAssembly member",
        ),
        (
            ReviewedPlatformBuildScenario::Web,
            ReviewedPlatformBuildAssertion::WebBundle,
            PlatformBuildObservations::Web { bundle_projection, .. },
        ) => expect_str(
            "bundle.projection",
            &bundle_projection,
            concat!(
                "index.html, main.js, asset-manifest.json, data files, references, and digests ",
                "equal the reviewed producer projection",
            ),
        ),
        (
            ReviewedPlatformBuildScenario::Web,
            ReviewedPlatformBuildAssertion::ManagedBootScripts,
            PlatformBuildObservations::Web {
                managed_boot_script_count,
                ..
            },
        ) => {
            if managed_boot_script_count == 0 {
                Ok(())
            } else {
                Err(format!(
                    "expected 0 managed boot scripts, observed {managed_boot_script_count}"
                ))
            }
        }
        (scenario, assertion, observations) => Err(format!(
            "reviewed platform-build assertion {assertion:?} does not match {scenario:?} \
             observations {observations:?}"
        )),
    }
}

fn expect_str(label: &str, actual: &str, expected: &str) -> Result<(), String> {
    if actual == expected {
        Ok(())
    } else {
        Err(format!("{label} expected `{expected}`, observed `{actual}`"))
    }
}

#[cfg(test)]
#[path = "../tests/scenario/reviewed_platform_build/mod.rs"]
mod tests;
