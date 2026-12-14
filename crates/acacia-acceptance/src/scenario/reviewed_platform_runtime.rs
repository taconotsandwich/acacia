mod files;
mod process;
mod projection;

use std::{collections::BTreeSet, rc::Rc};

use files::TargetRuntimeArtifacts;
pub use files::{TARGET_RUNTIME_EXECUTABLE_PATH_ENV, TARGET_RUNTIME_PACKAGE_PATH_ENV};
use projection::{TargetRuntimeAuthority, TargetRuntimeObservations, project_result};

use crate::{AcceptanceWorld, PlatformTarget};

const ARTIFACT_RESOURCE: &str = "target-runtime-producer-artifacts";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ReviewedPlatformRuntimeScenario {
    Windows,
    Ios,
    Android,
}

impl ReviewedPlatformRuntimeScenario {
    fn from_world(world: &AcceptanceWorld) -> Result<Self, String> {
        let scenario = match world.scope.plan().scenario_id().as_str() {
            "platform-windows-runtime-launch-001" => Self::Windows,
            "platform-ios-runtime-launch-001" => Self::Ios,
            "platform-android-runtime-launch-001" => Self::Android,
            other => {
                return Err(format!(
                    "reviewed platform-runtime binding does not own scenario `{other}`"
                ));
            }
        };
        let authored_target = world.scope.plan().metadata().platform_target;
        if authored_target != Some(scenario.target()) {
            return Err(format!(
                "reviewed platform-runtime scenario {:?} has authored target \
                 {authored_target:?}",
                scenario.target()
            ));
        }
        Ok(scenario)
    }

    const fn target(self) -> PlatformTarget {
        match self {
            Self::Windows => PlatformTarget::Windows,
            Self::Ios => PlatformTarget::Ios,
            Self::Android => PlatformTarget::Android,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum ReviewedPlatformRuntimeAssertion {
    ProbeProjection,
    ProducerArtifacts,
    TargetDevice,
}

#[derive(Debug, Default)]
pub(crate) struct ReviewedPlatformRuntimeDriver {
    scenario: Option<ReviewedPlatformRuntimeScenario>,
    artifacts: Option<Rc<TargetRuntimeArtifacts>>,
    observations: Option<TargetRuntimeObservations>,
    recorded: BTreeSet<ReviewedPlatformRuntimeAssertion>,
}

impl AcceptanceWorld {
    pub fn prepare_reviewed_platform_runtime(&mut self, expected_target: PlatformTarget) -> Result<(), String> {
        if self.reviewed_platform_runtime.scenario.is_some() {
            return Err("reviewed platform-runtime Given executed more than once".to_owned());
        }
        let scenario = ReviewedPlatformRuntimeScenario::from_world(self)?;
        require_target(scenario, expected_target)?;
        self.scope.install_constructed_workspace()?;
        let (workspace_root, _) = self
            .scope
            .workspace_paths()
            .ok_or_else(|| "reviewed platform runtime has no constructed workspace".to_owned())?;
        let artifacts = Rc::new(TargetRuntimeArtifacts::capture_from_environment(workspace_root)?);
        let close_artifacts = Rc::clone(&artifacts);
        self.scope
            .cleanup_resources
            .register(ARTIFACT_RESOURCE, move || close_artifacts.validate_unchanged())?;
        let configuration = self.scope.platform_build()?.target_device_configuration()?;
        if configuration.target() != scenario.target() {
            return Err(format!(
                "reviewed platform-runtime adapter retained `{}` for `{}`",
                configuration.target(),
                scenario.target()
            ));
        }
        self.reviewed_platform_runtime.scenario = Some(scenario);
        self.reviewed_platform_runtime.artifacts = Some(artifacts);
        Ok(())
    }

    pub fn execute_reviewed_platform_runtime(&mut self, expected_target: PlatformTarget) -> Result<(), String> {
        let scenario = self
            .reviewed_platform_runtime
            .scenario
            .ok_or_else(|| "reviewed platform-runtime When ran before Given".to_owned())?;
        require_target(scenario, expected_target)?;
        if self.reviewed_platform_runtime.observations.is_some() {
            return Err("reviewed platform-runtime When executed more than once".to_owned());
        }
        let artifacts = Rc::clone(
            self.reviewed_platform_runtime
                .artifacts
                .as_ref()
                .ok_or_else(|| "reviewed platform-runtime has no retained artifacts".to_owned())?,
        );
        let execution = process::execute(&mut self.scope, &artifacts)?;
        let configuration = self.scope.platform_build()?.target_device_configuration()?;
        let authority = TargetRuntimeAuthority::from_retained(&configuration, &artifacts);
        let observations = project_result(&authority, &execution.result);
        self.reviewed_platform_runtime.observations = Some(observations);
        Ok(())
    }

    pub fn record_reviewed_platform_runtime(
        &mut self,
        assertion: ReviewedPlatformRuntimeAssertion,
    ) -> Result<(), String> {
        let observations = self
            .reviewed_platform_runtime
            .observations
            .as_ref()
            .ok_or_else(|| "reviewed platform-runtime Then ran before When".to_owned())?;
        if !self.reviewed_platform_runtime.recorded.insert(assertion) {
            return Err(format!(
                "reviewed platform-runtime assertion {assertion:?} was verified more than once"
            ));
        }
        verify_observations(assertion, observations)
    }
}

fn verify_observations(
    assertion: ReviewedPlatformRuntimeAssertion,
    observations: &TargetRuntimeObservations,
) -> Result<(), String> {
    match assertion {
        ReviewedPlatformRuntimeAssertion::ProbeProjection => {
            if observations.frame_count != 3 {
                return Err(format!(
                    "expected target-probe frame count 3, observed {}",
                    observations.frame_count
                ));
            }
            if observations.world_projection != projection::EXPECTED_WORLD_OBSERVATION {
                return Err(observations.world_projection.clone());
            }
            Ok(())
        }
        ReviewedPlatformRuntimeAssertion::ProducerArtifacts => {
            if observations.package_provenance == projection::EXPECTED_PACKAGE_OBSERVATION {
                Ok(())
            } else {
                Err(observations.package_provenance.clone())
            }
        }
        ReviewedPlatformRuntimeAssertion::TargetDevice => {
            if observations.device_provenance == projection::EXPECTED_DEVICE_OBSERVATION {
                Ok(())
            } else {
                Err(observations.device_provenance.clone())
            }
        }
    }
}

fn require_target(scenario: ReviewedPlatformRuntimeScenario, expected: PlatformTarget) -> Result<(), String> {
    if scenario.target() == expected {
        Ok(())
    } else {
        Err(format!(
            "reviewed platform-runtime step expects `{expected}` but scenario owns `{}`",
            scenario.target()
        ))
    }
}

#[cfg(test)]
#[path = "../tests/scenario/reviewed_platform_runtime/mod.rs"]
mod tests;
