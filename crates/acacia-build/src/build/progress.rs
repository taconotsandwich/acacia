use std::io::Write;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Instant;

use acacia_editor_protocol::build::BuildStageTiming;

use super::BuildError;

const PLAYER_BUILD_STAGE_COUNT: usize = 16;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum BuildStage {
    ResolvePackages,
    ImportAssets,
    MergePackageAssets,
    ValidateProjectData,
    RunNativeBuildSteps,
    CompileScripts,
    CompileShaders,
    BuildNativePlugins,
    WriteRuntimeManifest,
    StageProjectSettings,
    PackNodes,
    PackContentGroups,
    GenerateCatalog,
    CompileRuntime,
    StagePlayer,
    BundlePlayer,
    MeasureBundle,
}

impl BuildStage {
    pub(super) const fn id(self) -> &'static str {
        match self {
            Self::ResolvePackages => "resolve_packages",
            Self::ImportAssets => "import_assets",
            Self::MergePackageAssets => "merge_package_assets",
            Self::ValidateProjectData => "validate_project_data",
            Self::RunNativeBuildSteps => "run_native_build_steps",
            Self::CompileScripts => "compile_scripts",
            Self::CompileShaders => "compile_shaders",
            Self::BuildNativePlugins => "build_native_plugins",
            Self::WriteRuntimeManifest => "write_runtime_manifest",
            Self::StageProjectSettings => "stage_project_settings",
            Self::PackNodes => "pack_nodes",
            Self::PackContentGroups => "pack_content_groups",
            Self::GenerateCatalog => "generate_catalog",
            Self::CompileRuntime => "compile_runtime",
            Self::StagePlayer => "stage_player",
            Self::BundlePlayer => "bundle_player",
            Self::MeasureBundle => "measure_bundle",
        }
    }

    const fn component(self) -> &'static str {
        match self {
            Self::ResolvePackages => "packages",
            Self::ImportAssets | Self::MergePackageAssets | Self::PackContentGroups => "assets",
            Self::ValidateProjectData => "project",
            Self::RunNativeBuildSteps => "native",
            Self::CompileScripts | Self::BuildNativePlugins => "scripting",
            Self::CompileShaders => "rendering",
            Self::WriteRuntimeManifest | Self::CompileRuntime => "runtime",
            Self::StageProjectSettings => "project",
            Self::PackNodes => "scene",
            Self::GenerateCatalog => "catalog",
            Self::StagePlayer | Self::BundlePlayer | Self::MeasureBundle => "player",
        }
    }

    const fn action(self) -> &'static str {
        match self {
            Self::ResolvePackages => "resolve dependencies",
            Self::ImportAssets => "import project assets",
            Self::MergePackageAssets => "merge package assets",
            Self::ValidateProjectData => "validate project data",
            Self::RunNativeBuildSteps => "run native build steps",
            Self::CompileScripts => "compile C# scripts",
            Self::CompileShaders => "compile shader library",
            Self::BuildNativePlugins => "build native plugins",
            Self::WriteRuntimeManifest => "write runtime metadata",
            Self::StageProjectSettings => "stage project settings",
            Self::PackNodes => "pack scene nodes",
            Self::CompileRuntime => "compile engine runtime",
            Self::PackContentGroups => "pack content groups",
            Self::GenerateCatalog => "generate asset catalog",
            Self::StagePlayer => "stage runtime and scripts",
            Self::BundlePlayer => "bundle target package",
            Self::MeasureBundle => "measure bundle size",
        }
    }
}

pub(super) struct BuildProgress<W> {
    output: W,
    completed: usize,
    total: usize,
    stages: Vec<BuildStageTiming>,
    cancellation: Option<Arc<AtomicBool>>,
}

/// The canceled process error of a build whose flag is set.
pub(super) fn check_cancellation(description: &str, cancellation: Option<&Arc<AtomicBool>>) -> Result<(), BuildError> {
    acacia_process_supervisor::check_cancellation(description, None, &|| {
        cancellation.is_some_and(|flag| flag.load(Ordering::Acquire))
    })
    .map_err(Into::into)
}

impl BuildProgress<std::io::Stderr> {
    pub(super) fn stderr(measure_bundle: bool, cancellation: Option<Arc<AtomicBool>>) -> Self {
        Self {
            cancellation,
            ..Self::new(
                std::io::stderr(),
                PLAYER_BUILD_STAGE_COUNT + usize::from(measure_bundle),
            )
        }
    }
}

impl<W: Write> BuildProgress<W> {
    pub(super) fn new(output: W, total: usize) -> Self {
        Self {
            output,
            completed: 0,
            total,
            stages: Vec::with_capacity(total),
            cancellation: None,
        }
    }

    pub(super) fn into_stages(self) -> Vec<BuildStageTiming> {
        self.stages
    }

    /// Runs one stage and times it. A canceled build starts no further stage.
    pub(super) fn run<T>(
        &mut self,
        stage: BuildStage,
        operation: impl FnOnce() -> Result<T, BuildError>,
    ) -> Result<T, BuildError> {
        check_cancellation(stage.action(), self.cancellation.as_ref())?;
        let index = self.completed + 1;
        let _ = writeln!(
            self.output,
            "[build {index}/{}] {}: {}",
            self.total,
            stage.component(),
            stage.action()
        );
        let _span = tracing::info_span!(
            target: "acacia::build",
            "build_stage",
            stage = stage.id(),
            component = stage.component(),
            action = stage.action(),
        )
        .entered();
        let started = Instant::now();
        let outcome = operation();
        let elapsed = started.elapsed();
        self.stages.push(BuildStageTiming {
            stage: stage.id().to_owned(),
            component: stage.component().to_owned(),
            action: stage.action().to_owned(),
            duration_ms: elapsed.as_secs_f64() * 1000.0,
        });
        match outcome {
            Ok(value) => {
                let _ = writeln!(
                    self.output,
                    "[build {index}/{}] {}: completed in {:.1?}",
                    self.total,
                    stage.component(),
                    elapsed
                );
                self.completed = index;
                Ok(value)
            }
            Err(error) => {
                let _ = writeln!(
                    self.output,
                    "[build {index}/{}] {}: {} after {:.1?}",
                    self.total,
                    stage.component(),
                    if error.is_canceled() { "canceled" } else { "failed" },
                    elapsed
                );
                Err(error)
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/build/progress/mod.rs"]
mod tests;
