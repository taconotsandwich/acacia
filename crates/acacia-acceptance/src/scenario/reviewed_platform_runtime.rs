mod artifact;
mod files;
mod process;
mod projection;

use std::{collections::BTreeSet, rc::Rc};

use files::TargetRuntimeArtifacts;
pub use files::{TARGET_RUNTIME_EXECUTABLE_PATH_ENV, TARGET_RUNTIME_PACKAGE_PATH_ENV};
use projection::{project_result, TargetRuntimeAuthority, TargetRuntimeObservations};

use crate::{
    AcceptanceWorld, ArtifactLogicalPath, ArtifactMediaType, ObservationId, ObservationUnit,
    ObservationValue, ObservedObservation, PlatformTarget, ScenarioArtifact, ScenarioArtifactId,
};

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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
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
    recorded: BTreeSet<String>,
}

impl AcceptanceWorld {
    pub fn prepare_reviewed_platform_runtime(
        &mut self,
        expected_target: PlatformTarget,
    ) -> Result<(), String> {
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
        let artifacts = Rc::new(TargetRuntimeArtifacts::capture_from_environment(
            workspace_root,
        )?);
        let close_artifacts = Rc::clone(&artifacts);
        self.scope
            .cleanup_resources
            .register(ARTIFACT_RESOURCE, move || {
                close_artifacts.validate_unchanged()
            })?;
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

    pub fn execute_reviewed_platform_runtime(
        &mut self,
        expected_target: PlatformTarget,
    ) -> Result<(), String> {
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
        record_protocol_artifact(
            &mut self.scope,
            "target-runtime.request",
            "target-runtime/request.json",
            &execution.request_bytes,
        )?;
        record_protocol_artifact(
            &mut self.scope,
            "target-runtime.result",
            "target-runtime/result.json",
            &execution.result_bytes,
        )?;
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
        let projected = projected_observations(assertion, observations);
        for (id, unit, value) in projected {
            if !self
                .reviewed_platform_runtime
                .recorded
                .insert(id.to_owned())
            {
                return Err(format!(
                    "reviewed platform-runtime observation `{id}` was recorded more than once"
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
    assertion: ReviewedPlatformRuntimeAssertion,
    observations: &TargetRuntimeObservations,
) -> Vec<(&'static str, ObservationUnit, ObservationValue)> {
    match assertion {
        ReviewedPlatformRuntimeAssertion::ProbeProjection => vec![
            (
                "target-probe.frame-count",
                ObservationUnit::Count,
                ObservationValue::U64(observations.frame_count),
            ),
            text(
                "target-probe.world-projection",
                observations.world_projection.clone(),
            ),
        ],
        ReviewedPlatformRuntimeAssertion::ProducerArtifacts => vec![text(
            "target-probe.package-provenance",
            observations.package_provenance.clone(),
        )],
        ReviewedPlatformRuntimeAssertion::TargetDevice => vec![text(
            "target-probe.device-provenance",
            observations.device_provenance.clone(),
        )],
    }
}

fn require_target(
    scenario: ReviewedPlatformRuntimeScenario,
    expected: PlatformTarget,
) -> Result<(), String> {
    if scenario.target() == expected {
        Ok(())
    } else {
        Err(format!(
            "reviewed platform-runtime step expects `{expected}` but scenario owns `{}`",
            scenario.target()
        ))
    }
}

fn text(id: &'static str, value: String) -> (&'static str, ObservationUnit, ObservationValue) {
    (id, ObservationUnit::Unitless, ObservationValue::Text(value))
}

fn record_protocol_artifact(
    scope: &mut super::ScenarioScope,
    id: &str,
    logical_path: &str,
    bytes: &[u8],
) -> Result<(), String> {
    scope.record_artifact(ScenarioArtifact::from_bytes(
        ScenarioArtifactId::parse(id).map_err(|error| error.to_string())?,
        ArtifactLogicalPath::parse(logical_path).map_err(|error| error.to_string())?,
        ArtifactMediaType::parse("application/json").map_err(|error| error.to_string())?,
        bytes,
    ))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    #[test]
    fn reviewed_then_bindings_cover_each_catalog_observation_once() {
        let observations = TargetRuntimeObservations {
            frame_count: 2,
            world_projection: "wrong world".to_owned(),
            package_provenance: "wrong producer".to_owned(),
            device_provenance: "wrong device".to_owned(),
        };
        let actual = [
            ReviewedPlatformRuntimeAssertion::ProbeProjection,
            ReviewedPlatformRuntimeAssertion::ProducerArtifacts,
            ReviewedPlatformRuntimeAssertion::TargetDevice,
        ]
        .into_iter()
        .flat_map(|assertion| projected_observations(assertion, &observations))
        .map(|(id, unit, value)| (id.to_owned(), (unit, value)))
        .collect::<BTreeMap<_, _>>();

        assert_eq!(
            actual,
            BTreeMap::from([
                (
                    "target-probe.device-provenance".to_owned(),
                    (
                        ObservationUnit::Unitless,
                        ObservationValue::Text("wrong device".to_owned()),
                    ),
                ),
                (
                    "target-probe.frame-count".to_owned(),
                    (ObservationUnit::Count, ObservationValue::U64(2)),
                ),
                (
                    "target-probe.package-provenance".to_owned(),
                    (
                        ObservationUnit::Unitless,
                        ObservationValue::Text("wrong producer".to_owned()),
                    ),
                ),
                (
                    "target-probe.world-projection".to_owned(),
                    (
                        ObservationUnit::Unitless,
                        ObservationValue::Text("wrong world".to_owned()),
                    ),
                ),
            ])
        );
    }
}
