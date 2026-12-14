mod artifact;
#[cfg(test)]
#[path = "../tests/scenario/reviewed_gpu/device/mod.rs"]
mod device;
mod observations;
mod process;
mod protocol;

use std::collections::BTreeSet;

use crate::AcceptanceWorld;

#[cfg(test)]
pub(in crate::scenario) use artifact::GpuTeardownArtifact;
pub(in crate::scenario) use artifact::{GpuIdentityArtifact, GpuWorkerArtifact, GpuWorkerCase, GpuWorkerResult};
#[cfg(test)]
pub(in crate::scenario) use device::{GpuReadbackSession, run_with_gpu_lease};
pub(in crate::scenario) use protocol::{
    GPU_CAPABILITY_ENV_VALUE, RESULT_FILE, WORKER_CASE_ENV, WORKER_RESULT_ENV, read_strict_result,
};
#[cfg(test)]
pub(in crate::scenario) use protocol::{publish_worker_result, worker_paths};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum GpuScenario {
    Quadrant,
    Resize,
}

impl GpuScenario {
    fn from_world(world: &AcceptanceWorld) -> Result<Self, String> {
        match world.scope.plan().execution_id().scenario_id().as_str() {
            "gpu-quadrant-readback-001" => Ok(Self::Quadrant),
            "gpu-resize-integrity-001" => Ok(Self::Resize),
            other => Err(format!("reviewed GPU binding does not own scenario `{other}`")),
        }
    }

    const fn worker_case(self) -> GpuWorkerCase {
        match self {
            Self::Quadrant => GpuWorkerCase::QuadrantReadback,
            Self::Resize => GpuWorkerCase::ResizeIntegrity,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum ReviewedGpuAssertion {
    ReadbackLayout,
    ActivePixels,
    PaddingIntegrity,
    ReplacementIdentity,
    ReplacementPixels,
    NoStaleBytes,
}

#[derive(Debug, Default)]
pub(crate) struct ReviewedGpuDriver {
    scenario: Option<GpuScenario>,
    artifact: Option<GpuWorkerArtifact>,
    recorded: BTreeSet<ReviewedGpuAssertion>,
}

impl AcceptanceWorld {
    pub fn prepare_reviewed_gpu_given(&mut self) -> Result<(), String> {
        if self.reviewed_gpu.scenario.is_some() {
            return Err("reviewed GPU Given executed more than once".to_owned());
        }
        let scenario = GpuScenario::from_world(self)?;
        self.scope.install_constructed_workspace()?;
        self.reviewed_gpu.scenario = Some(scenario);
        Ok(())
    }

    pub fn execute_reviewed_gpu_when(&mut self) -> Result<(), String> {
        let scenario = self
            .reviewed_gpu
            .scenario
            .ok_or_else(|| "reviewed GPU When ran before Given".to_owned())?;
        if self.reviewed_gpu.artifact.is_some() {
            return Err("reviewed GPU When executed more than once".to_owned());
        }
        let artifact = process::execute(&mut self.scope, scenario.worker_case())?;
        self.reviewed_gpu.artifact = Some(artifact);
        Ok(())
    }

    pub fn record_reviewed_gpu_then(&mut self, assertion: ReviewedGpuAssertion) -> Result<(), String> {
        let scenario = self
            .reviewed_gpu
            .scenario
            .ok_or_else(|| "reviewed GPU Then ran before Given".to_owned())?;
        let artifact = self
            .reviewed_gpu
            .artifact
            .as_ref()
            .ok_or_else(|| "reviewed GPU Then ran before When".to_owned())?
            .clone();
        let required_scenario = match assertion {
            ReviewedGpuAssertion::ReadbackLayout
            | ReviewedGpuAssertion::ActivePixels
            | ReviewedGpuAssertion::PaddingIntegrity => GpuScenario::Quadrant,
            ReviewedGpuAssertion::ReplacementIdentity
            | ReviewedGpuAssertion::ReplacementPixels
            | ReviewedGpuAssertion::NoStaleBytes => GpuScenario::Resize,
        };
        if scenario != required_scenario {
            return Err(format!(
                "reviewed GPU assertion {assertion:?} does not belong to {scenario:?}"
            ));
        }
        if !self.reviewed_gpu.recorded.insert(assertion) {
            return Err(format!(
                "reviewed GPU assertion {assertion:?} was verified more than once"
            ));
        }
        match (scenario, artifact.result()) {
            (GpuScenario::Quadrant, GpuWorkerResult::QuadrantReadback { observation }) => {
                observations::verify_quadrant(observation, assertion)
            }
            (GpuScenario::Resize, GpuWorkerResult::ResizeIntegrity { observation }) => {
                observations::verify_resize(observation, assertion)
            }
            (scenario, result) => Err(format!(
                "reviewed GPU scenario {scenario:?} received incompatible worker result \
                 {result:?}"
            )),
        }
    }
}
