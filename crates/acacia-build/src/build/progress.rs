use std::io::Write;
use std::time::Instant;

use super::CliError;

const PLAYER_BUILD_STAGE_COUNT: usize = 15;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum BuildStage {
    ResolvePackages,
    ImportAssets,
    MergePackageAssets,
    ValidateAudioBuses,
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
    const fn component(self) -> &'static str {
        match self {
            Self::ResolvePackages => "packages",
            Self::ImportAssets | Self::MergePackageAssets | Self::PackContentGroups => "assets",
            Self::ValidateAudioBuses => "audio",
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
            Self::ValidateAudioBuses => "validate audio buses",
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
}

impl BuildProgress<std::io::Stderr> {
    pub(super) fn stderr(measure_bundle: bool) -> Self {
        Self::new(
            std::io::stderr(),
            PLAYER_BUILD_STAGE_COUNT + usize::from(measure_bundle),
        )
    }
}

impl<W: Write> BuildProgress<W> {
    fn new(output: W, total: usize) -> Self {
        Self {
            output,
            completed: 0,
            total,
        }
    }

    pub(super) fn run<T>(
        &mut self,
        stage: BuildStage,
        operation: impl FnOnce() -> Result<T, CliError>,
    ) -> Result<T, CliError> {
        let index = self.completed + 1;
        let _ = writeln!(
            self.output,
            "[build {index}/{}] {}: {}",
            self.total,
            stage.component(),
            stage.action()
        );
        let started = Instant::now();
        match operation() {
            Ok(value) => {
                let _ = writeln!(
                    self.output,
                    "[build {index}/{}] {}: completed in {:.1?}",
                    self.total,
                    stage.component(),
                    started.elapsed()
                );
                self.completed = index;
                Ok(value)
            }
            Err(error) => {
                let _ = writeln!(
                    self.output,
                    "[build {index}/{}] {}: failed after {:.1?}",
                    self.total,
                    stage.component(),
                    started.elapsed()
                );
                Err(error)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_reports_component_boundaries_and_optional_measurement() {
        let mut output = Vec::new();
        {
            let mut progress = BuildProgress::new(&mut output, PLAYER_BUILD_STAGE_COUNT + 1);

            progress.run(BuildStage::CompileShaders, || Ok(())).unwrap();
            progress.run(BuildStage::CompileRuntime, || Ok(())).unwrap();
            progress.run(BuildStage::MeasureBundle, || Ok(())).unwrap();
        }

        let output = String::from_utf8(output).unwrap();
        assert!(output.contains("[build 1/16] rendering: compile shader library"));
        assert!(output.contains("[build 2/16] runtime: compile engine runtime"));
        assert!(output.contains("[build 3/16] player: measure bundle size"));
    }

    #[test]
    fn failed_stage_is_named_and_does_not_advance_progress() {
        let mut output = Vec::new();
        let error = {
            let mut progress = BuildProgress::new(&mut output, PLAYER_BUILD_STAGE_COUNT);

            let error = progress
                .run(BuildStage::ImportAssets, || {
                    Err::<(), _>(CliError::Other("fixture failure".to_string()))
                })
                .unwrap_err();
            progress.run(BuildStage::ImportAssets, || Ok(())).unwrap();
            error
        };
        assert_eq!(error.to_string(), "fixture failure");

        let output = String::from_utf8(output).unwrap();
        assert!(output.contains("[build 1/15] assets: failed after"));
        assert_eq!(
            output
                .lines()
                .filter(|line| line.starts_with("[build 1/15] assets:"))
                .count(),
            4
        );
    }
}
