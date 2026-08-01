use std::collections::BTreeSet;

use super::{Step, StepKind};
use crate::verify::RequiredCapabilityKind;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum StepResource {
    CoreClr,
    DotnetOutput,
    GpuAdapter,
    RuntimeWasm,
    TargetDevice,
    UiSession,
}

impl StepResource {
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::CoreClr => "coreclr",
            Self::DotnetOutput => "dotnet-output",
            Self::GpuAdapter => "gpu-adapter",
            Self::RuntimeWasm => "runtime-wasm",
            Self::TargetDevice => "target-device",
            Self::UiSession => "ui-session",
        }
    }
}

impl Step {
    pub(crate) fn after(mut self, step_id: &'static str) -> Self {
        self.dependencies.push(step_id);
        self
    }

    pub(crate) fn using_exclusive_resource(mut self, resource: StepResource) -> Self {
        self.exclusive_resources.push(resource);
        self
    }

    pub(crate) fn scheduling_resources(&self) -> Vec<StepResource> {
        let mut resources = self
            .exclusive_resources
            .iter()
            .copied()
            .collect::<BTreeSet<_>>();
        if self.program == "dotnet" {
            resources.insert(StepResource::DotnetOutput);
        }
        if matches!(self.kind, StepKind::UiSessionRequired(_)) {
            resources.insert(StepResource::UiSession);
        }
        if self.evidence_policy.required_capability() == Some(RequiredCapabilityKind::GpuAdapter)
            || self
                .env
                .iter()
                .any(|(key, value)| *key == "ACACIA_REQUIRE_GPU" && *value == "1")
        {
            resources.insert(StepResource::GpuAdapter);
        }
        if self
            .env
            .iter()
            .any(|(key, value)| *key == "ACACIA_REQUIRE_TARGET_DEVICE" && *value == "1")
        {
            resources.insert(StepResource::TargetDevice);
        }
        resources.into_iter().collect()
    }
}
