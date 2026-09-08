use std::collections::BTreeSet;

use super::{Step, StepKind};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum StepResource {
    CoreClr,
    DotnetOutput,
    FeatureCoverage,
    Gpu,
    NoStdHost,
    ProjectPlayBuild,
    RuntimeWasm,
    TargetDevice,
    UiSession,
}

impl StepResource {
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::CoreClr => "coreclr",
            Self::DotnetOutput => "dotnet-output",
            Self::FeatureCoverage => "feature-coverage",
            Self::Gpu => "gpu",
            Self::NoStdHost => "nostd-host",
            Self::ProjectPlayBuild => "project-play-build",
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
        // The managed fixture builds share one MSBuild output tree, so two of
        // them running at once corrupt each other's intermediate files. Step
        // configuration already requires every managed fixture step to set
        // this, so deriving the exclusion here covers the whole catalog and
        // cannot be forgotten by a step added later.
        if self
            .env
            .iter()
            .any(|(key, value)| *key == "ACACIA_REQUIRE_DOTNET" && *value == "1")
        {
            resources.insert(StepResource::DotnetOutput);
        }
        // A host has one adapter, so two GPU steps running at once contend for
        // it: they oversubscribe the rasterizer on a software adapter and can
        // wedge each other on a hardware one. Step configuration already
        // requires every gpu-adapter step to set this, so deriving the
        // exclusion here covers the whole catalog and cannot be forgotten by a
        // step added later. Steps still run their own tests in parallel; only
        // the overlap between steps is removed.
        if self
            .env
            .iter()
            .any(|(key, value)| *key == "ACACIA_REQUIRE_GPU" && *value == "1")
        {
            resources.insert(StepResource::Gpu);
        }
        // A configured runner owns one target device, so target-device steps
        // must not overlap.
        if self.requires_target_device() {
            resources.insert(StepResource::TargetDevice);
        }
        resources.into_iter().collect()
    }
}
