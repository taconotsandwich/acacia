use acacia_gpu::{DeviceClass, PhysicalDeviceId};
use serde::{Deserialize, Serialize};

use crate::{
    CapabilityProbeFacts, CapabilityProbeLease, QuadrantReadbackObservation,
    ResizeReadbackObservation,
};

const RESULT_SCHEMA: &str = "acacia-gpu-worker-result";
const RESULT_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(in crate::scenario) enum GpuWorkerCase {
    QuadrantReadback,
    ResizeIntegrity,
}

impl GpuWorkerCase {
    pub(in crate::scenario) const fn as_str(self) -> &'static str {
        match self {
            Self::QuadrantReadback => "quadrant-readback",
            Self::ResizeIntegrity => "resize-integrity",
        }
    }

    #[cfg(test)]
    pub(in crate::scenario) fn parse(value: &str) -> Result<Self, String> {
        match value {
            "quadrant-readback" => Ok(Self::QuadrantReadback),
            "resize-integrity" => Ok(Self::ResizeIntegrity),
            other => Err(format!("unknown GPU worker case `{other}`")),
        }
    }

    pub(in crate::scenario) const fn helper_name(self) -> &'static str {
        "scenario::tests::build_package_platform::gpu::worker::gpu_readback_worker"
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::scenario) struct GpuIdentityArtifact {
    backend_id: u64,
    backend_name: String,
    adapter_name: String,
    device_class: DeviceClass,
    vendor_id: Option<u32>,
    device_id: Option<u32>,
    driver: Option<String>,
    physical_device_id: Option<PhysicalDeviceId>,
    selection_attempt_count: usize,
}

impl GpuIdentityArtifact {
    pub(in crate::scenario) fn from_facts(
        facts: &CapabilityProbeFacts,
        physical_device_id: Option<PhysicalDeviceId>,
    ) -> Result<Self, String> {
        let CapabilityProbeFacts::Gpu {
            backend_id,
            backend_name,
            // The enumeration index is per process: Mesa's device-select layer
            // orders Vulkan devices by the display environment, which the
            // worker does not inherit.
            adapter_backend_index: _,
            adapter_name,
            device_class,
            vendor_id,
            device_id,
            driver,
            selection_attempt_count,
        } = facts
        else {
            return Err("GPU identity requires GPU capability facts".to_owned());
        };
        let identity = Self {
            backend_id: *backend_id,
            backend_name: backend_name.clone(),
            adapter_name: adapter_name.clone(),
            device_class: *device_class,
            vendor_id: *vendor_id,
            device_id: *device_id,
            driver: driver.clone(),
            physical_device_id,
            selection_attempt_count: *selection_attempt_count,
        };
        identity.validate()?;
        Ok(identity)
    }

    pub(in crate::scenario) fn from_lease(lease: &CapabilityProbeLease) -> Result<Self, String> {
        let device = lease
            .gpu_device()
            .map_err(|error| format!("validate retained GPU lease: {error}"))?;
        Self::from_facts(
            lease.facts(),
            device.adapter_info().physical_device_id.clone(),
        )
    }

    fn validate(&self) -> Result<(), String> {
        if self.backend_id == 0 {
            return Err("GPU identity backend ID must not be zero".to_owned());
        }
        if self.backend_name.trim().is_empty() || self.adapter_name.trim().is_empty() {
            return Err("GPU identity names must not be blank".to_owned());
        }
        if self
            .driver
            .as_ref()
            .is_some_and(|driver| driver.trim().is_empty())
        {
            return Err("GPU identity driver must not be blank when present".to_owned());
        }
        if self.selection_attempt_count == 0 {
            return Err("GPU identity must retain at least one selection attempt".to_owned());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::scenario) struct GpuTeardownArtifact {
    pub(in crate::scenario) remaining_texture_count: usize,
    pub(in crate::scenario) device_lost: bool,
    pub(in crate::scenario) submission_drain_completed: bool,
}

impl GpuTeardownArtifact {
    fn validate(&self) -> Result<(), String> {
        if self.remaining_texture_count != 0 {
            return Err(format!(
                "GPU worker retained {} texture handles after close",
                self.remaining_texture_count
            ));
        }
        if self.device_lost {
            return Err("GPU worker device was lost before teardown completed".to_owned());
        }
        if !self.submission_drain_completed {
            return Err("GPU worker did not drain submitted work before close".to_owned());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub(in crate::scenario) enum GpuWorkerResult {
    QuadrantReadback {
        observation: QuadrantReadbackObservation,
    },
    ResizeIntegrity {
        observation: ResizeReadbackObservation,
    },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::scenario) struct GpuWorkerArtifact {
    schema: String,
    version: u32,
    case: GpuWorkerCase,
    probe_id: String,
    identity: GpuIdentityArtifact,
    result: GpuWorkerResult,
    teardown: GpuTeardownArtifact,
}

impl GpuWorkerArtifact {
    #[cfg(test)]
    pub(in crate::scenario) fn new(
        case: GpuWorkerCase,
        probe_id: String,
        identity: GpuIdentityArtifact,
        result: GpuWorkerResult,
        teardown: GpuTeardownArtifact,
    ) -> Result<Self, String> {
        let artifact = Self {
            schema: RESULT_SCHEMA.to_owned(),
            version: RESULT_VERSION,
            case,
            probe_id,
            identity,
            result,
            teardown,
        };
        artifact.validate(case)?;
        Ok(artifact)
    }

    pub(in crate::scenario) fn validate(&self, expected_case: GpuWorkerCase) -> Result<(), String> {
        if self.schema != RESULT_SCHEMA {
            return Err(format!(
                "GPU worker schema `{}` is not `{RESULT_SCHEMA}`",
                self.schema
            ));
        }
        if self.version != RESULT_VERSION {
            return Err(format!(
                "GPU worker schema version {} is not {RESULT_VERSION}",
                self.version
            ));
        }
        if self.case != expected_case {
            return Err(format!(
                "GPU worker returned {:?} for {expected_case:?}",
                self.case
            ));
        }
        if self.probe_id.trim().is_empty() {
            return Err("GPU worker probe ID must not be blank".to_owned());
        }
        self.identity.validate()?;
        self.teardown.validate()?;
        let result_matches = matches!(
            (self.case, &self.result),
            (
                GpuWorkerCase::QuadrantReadback,
                GpuWorkerResult::QuadrantReadback { .. }
            ) | (
                GpuWorkerCase::ResizeIntegrity,
                GpuWorkerResult::ResizeIntegrity { .. }
            )
        );
        if !result_matches {
            return Err(format!(
                "GPU worker case {:?} does not match result {:?}",
                self.case, self.result
            ));
        }
        Ok(())
    }

    pub(in crate::scenario) fn validate_parent_lease(
        &self,
        lease: &CapabilityProbeLease,
    ) -> Result<(), String> {
        let expected = GpuIdentityArtifact::from_lease(lease)?;
        if self.probe_id != lease.probe_id() {
            return Err(format!(
                "GPU worker retained probe `{}` instead of parent probe `{}`",
                self.probe_id,
                lease.probe_id()
            ));
        }
        if self.identity != expected {
            return Err(format!(
                "GPU worker device identity differs from parent retained lease: \
                 expected {expected:?}, observed {:?}",
                self.identity
            ));
        }
        Ok(())
    }

    #[cfg(test)]
    pub(in crate::scenario) const fn case(&self) -> GpuWorkerCase {
        self.case
    }

    pub(in crate::scenario) const fn result(&self) -> &GpuWorkerResult {
        &self.result
    }
}
