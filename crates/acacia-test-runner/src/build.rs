use std::{
    io::Write,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use crate::{TestBuildRequest, TestImage, TestRuntime, TestTarget};
use acacia_asset::RuntimeRole;
use acacia_build::build::{BuildProgress, BuildStage, BuildStageError};
use acacia_project::{
    manifest::ProjectManifest,
    native_plugins::{
        ResolvedNativePlugin, build_plugin_library,
        play_image::{ProjectImageBuild, ProjectImageBuildOptions, ProjectTestImage, ScriptImageMode},
        resolve_native_plugins,
    },
};
use acacia_test::{FailureKind, TestFailure, TestHost};

#[derive(Debug)]
struct TestStageFailure(TestFailure);

impl From<TestFailure> for TestStageFailure {
    fn from(failure: TestFailure) -> Self {
        Self(failure)
    }
}

impl BuildStageError for TestStageFailure {
    fn is_canceled(&self) -> bool {
        self.0.kind == FailureKind::Canceled
    }

    fn from_cancellation(error: acacia_process_supervisor::ProcessRunError) -> Self {
        Self(process_failure(error))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct ImageBuildPlan {
    run_native_build_steps: bool,
    compile_scripts: bool,
    build_native_plugins: bool,
}

impl ImageBuildPlan {
    fn for_project(project: &Path, manifest: &ProjectManifest) -> Self {
        let run_native_build_steps = acacia_project::native_build::has_applicable_native_steps(
            &manifest.build.native,
            acacia_project::bundle_staging::host_platform_token(),
        );
        let compile_scripts = !matches!(
            acacia_project::scaffold::resolve_entry_csproj(
                &project.join("assets/scripts/csharp"),
                manifest.scripting.entry_assembly.as_deref(),
            ),
            Err(acacia_project::scaffold::EntryProjectError::NoCsproj(_))
        );
        let build_native_plugins = manifest
            .native_plugins
            .values()
            .any(|plugin| plugin.crate_path().is_some());
        Self {
            run_native_build_steps,
            compile_scripts,
            build_native_plugins,
        }
    }

    const fn total_stages(self) -> usize {
        3 + self.run_native_build_steps as usize + self.compile_scripts as usize + self.build_native_plugins as usize
    }
}

trait HostImageStages {
    type Built;

    fn import_assets(&mut self) -> Result<(), TestFailure>;
    fn run_native_build_steps(&mut self) -> Result<(), TestFailure>;
    fn compile_scripts(&mut self) -> Result<(), TestFailure>;
    fn build_native_plugins(&mut self) -> Result<Vec<ResolvedNativePlugin>, TestFailure>;
    fn compile_test_image(
        &mut self,
        tests: ProjectTestImage,
        plugins: Vec<ResolvedNativePlugin>,
    ) -> Result<Self::Built, TestFailure>;
    fn publish_test_image(&mut self, built: Self::Built) -> Result<TestImage, TestFailure>;
}

fn run_host_image_stages<W: Write, S: HostImageStages>(
    plan: ImageBuildPlan,
    tests: ProjectTestImage,
    progress: &mut BuildProgress<W>,
    stages: &mut S,
) -> Result<TestImage, TestFailure> {
    let outcome: Result<TestImage, TestStageFailure> = (|| {
        // Prepare the editor import target before compiling or publishing the
        // native discovery image so discovery and App sessions mount current
        // editor outputs (and never fail on an absent target manifest).
        progress.run(BuildStage::ImportAssets, || {
            stages.import_assets().map_err(TestStageFailure)
        })?;
        if plan.run_native_build_steps {
            // Run declared native build steps once per test image before C# test compilation.
            progress.run(BuildStage::RunNativeBuildSteps, || {
                stages.run_native_build_steps().map_err(TestStageFailure)
            })?;
        }
        if plan.compile_scripts {
            progress.run(BuildStage::CompileScripts, || {
                stages.compile_scripts().map_err(TestStageFailure)
            })?;
        } else {
            stages.compile_scripts().map_err(TestStageFailure)?;
        }
        let plugins = if plan.build_native_plugins {
            progress.run(BuildStage::BuildNativePlugins, || {
                stages.build_native_plugins().map_err(TestStageFailure)
            })?
        } else {
            Vec::new()
        };
        let built = progress.run(BuildStage::CompileTestImage, || {
            stages.compile_test_image(tests, plugins).map_err(TestStageFailure)
        })?;
        progress.run(BuildStage::PublishTestImage, || {
            stages.publish_test_image(built).map_err(TestStageFailure)
        })
    })();
    outcome.map_err(|failure| failure.0)
}

struct RealHostImageStages<'a> {
    project: &'a Path,
    manifest: &'a ProjectManifest,
    deadline: std::time::Instant,
    canceled: &'a Arc<AtomicBool>,
}

impl HostImageStages for RealHostImageStages<'_> {
    type Built = ProjectImageBuild;

    fn import_assets(&mut self) -> Result<(), TestFailure> {
        prepare_editor_imports(self.project, self.deadline, self.canceled)
    }

    fn run_native_build_steps(&mut self) -> Result<(), TestFailure> {
        let should_cancel = || self.canceled.load(Ordering::Acquire);
        acacia_project::native_build::run_host_dev_native_build_steps(
            self.project,
            &self.manifest.build.native,
            Some(self.deadline),
            &should_cancel,
        )
        .map(|_| ())
        .map_err(native_build_failure)
    }

    fn compile_scripts(&mut self) -> Result<(), TestFailure> {
        acacia_build::build::compile_managed_project_tests(self.project, self.canceled, self.deadline)
            .map(|_| ())
            .map_err(build_failure)
    }

    fn build_native_plugins(&mut self) -> Result<Vec<ResolvedNativePlugin>, TestFailure> {
        let should_cancel = || self.canceled.load(Ordering::Acquire);
        let plugins = resolve_native_plugins(self.project, self.manifest, Some(self.deadline), &should_cancel)
            .map_err(|error| build_failure(error.into()))?;
        // The image loads these when it starts, as Play does.
        for plugin in plugins.iter().filter(|plugin| !plugin.links_script_api) {
            build_plugin_library(self.project, plugin, Some(self.deadline), &should_cancel)
                .map_err(|error| build_failure(error.into()))?;
        }
        Ok(plugins
            .into_iter()
            .filter(|plugin| plugin.needs_script_host(true))
            .collect())
    }

    fn compile_test_image(
        &mut self,
        tests: ProjectTestImage,
        plugins: Vec<ResolvedNativePlugin>,
    ) -> Result<ProjectImageBuild, TestFailure> {
        let should_cancel = || self.canceled.load(Ordering::Acquire);
        let build = ProjectImageBuild::generate(
            self.project,
            &plugins,
            ProjectImageBuildOptions {
                target: None,
                release: false,
                role: RuntimeRole::Client,
                mode: ScriptImageMode::Play,
                tests,
            },
            Some(self.deadline),
            &should_cancel,
        )
        .map_err(play_image_failure)?;
        let output = acacia_process_supervisor::run_captured(
            &mut build.command().map_err(play_image_failure)?,
            "project test build",
            Some(self.deadline),
            &should_cancel,
            &[],
        )
        .map_err(process_failure)?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format_play_test_build_failure(output.status, &stderr));
        }
        Ok(build)
    }

    fn publish_test_image(&mut self, built: ProjectImageBuild) -> Result<TestImage, TestFailure> {
        let should_cancel = || self.canceled.load(Ordering::Acquire);
        built
            .publish(Some(self.deadline), &should_cancel)
            .map(|image| TestImage::native(image.executable))
            .map_err(play_image_failure)
    }
}

/// Build the image of `request` for the project at `project`. A Player image is
/// bundled into `folder`, the folder of the run that starts it, which keeps it
/// from every other build of the project and goes when the run ends; without
/// one, into the `bundle` folder of its product, where the next Player build
/// of the same product replaces it.
pub fn project_image(
    project: &Path,
    request: TestBuildRequest,
    overrides: &acacia_build::EnvOverrides,
    folder: Option<&acacia_run::RunFolder>,
    canceled: &Arc<AtomicBool>,
) -> Result<TestImage, TestFailure> {
    let _span = tracing::info_span!(
        target: "acacia::test_runner",
        "test_build_project_image",
        project = %project.display(),
    )
    .entered();
    let deadline = request.deadline()?;
    let should_cancel = || canceled.load(Ordering::Acquire);
    acacia_process_supervisor::check_cancellation("build project tests", Some(deadline), &should_cancel)
        .map_err(process_failure)?;
    if request.host != TestHost::Player
        && (request.target != TestTarget::Native || request.runtime != TestRuntime::Default)
    {
        return Err(TestFailure::new(
            FailureKind::Capability,
            "platform and managed runtime selection require the Player host",
        ));
    }
    if request.host == TestHost::Player {
        use acacia_build::TargetPlatform;
        let target = match request.target {
            TestTarget::Native => {
                TargetPlatform::detect_native_host().ok_or_else(|| setup("no native Player target is available"))?
            }
            TestTarget::Web => TargetPlatform::Web,
            TestTarget::Android => TargetPlatform::Android,
            TestTarget::IosSimulator => TargetPlatform::IosSimulator,
        };
        let options = player_build_options(target, request.runtime, overrides, folder)?;
        let build = acacia_build::build::build_packaged_project_tests(project, options, canceled, deadline)
            .map_err(build_failure)?;
        return Ok(TestImage {
            target: request.target,
            artifact: build.product_path,
            executable: build.executable,
            bundle_id: build.bundle_id,
        });
    }
    let tests = match request.host {
        TestHost::App => ProjectTestImage::App,
        TestHost::Editor => ProjectTestImage::Editor,
        TestHost::Player => unreachable!("Player host returns before Play-image generation"),
        host => {
            return Err(TestFailure::new(
                FailureKind::Capability,
                format!("no project test image builds for the {host:?} host"),
            ));
        }
    };
    let manifest = ProjectManifest::load(project).map_err(setup)?;
    let plan = ImageBuildPlan::for_project(project, &manifest);
    let mut progress = BuildProgress::new(std::io::stderr(), plan.total_stages())
        .with_cancellation(Some(Arc::clone(canceled)))
        .with_deadline(Some(deadline));
    let mut stages = RealHostImageStages {
        project,
        manifest: &manifest,
        deadline,
        canceled,
    };
    run_host_image_stages(plan, tests, &mut progress, &mut stages)
}

/// What the Player build for `target` with `runtime` is built with: `overrides`,
/// and its bundle in `folder` when there is one.
fn player_build_options(
    target: acacia_build::TargetPlatform,
    runtime: TestRuntime,
    overrides: &acacia_build::EnvOverrides,
    folder: Option<&acacia_run::RunFolder>,
) -> Result<acacia_build::build::TestPlayerBuildOptions, TestFailure> {
    let (profile, managed_mode) = player_runtime(target, runtime)?;
    let bundle_dir = match folder {
        Some(folder) => Some(folder.bundle_dir(RuntimeRole::Client, target).map_err(setup)?),
        None => None,
    };
    Ok(acacia_build::build::TestPlayerBuildOptions {
        target,
        profile,
        options: acacia_build::BuildOptions {
            managed_mode,
            overrides: overrides.clone(),
            bundle_dir,
            ..Default::default()
        },
    })
}

fn player_runtime(
    target: acacia_build::TargetPlatform,
    runtime: TestRuntime,
) -> Result<(acacia_build::BuildProfile, Option<acacia_build::ManagedHostMode>), TestFailure> {
    use acacia_build::{BuildProfile, ManagedHostMode, TargetPlatform};
    match runtime {
        TestRuntime::Default => Ok((BuildProfile::Dev, None)),
        _ if target == TargetPlatform::Web => Err(TestFailure::new(
            FailureKind::Capability,
            "web Player tests require the default managed runtime",
        )),
        TestRuntime::Coreclr if target.requires_nativeaot() => Err(TestFailure::new(
            FailureKind::Capability,
            "mobile Player tests require NativeAOT; CoreCLR is unavailable",
        )),
        TestRuntime::Nativeaot if target.requires_nativeaot() => Ok((BuildProfile::Release, None)),
        TestRuntime::Coreclr => Ok((BuildProfile::Release, Some(ManagedHostMode::CoreClr))),
        TestRuntime::Nativeaot => Ok((BuildProfile::Release, Some(ManagedHostMode::NativeAot))),
    }
}

fn prepare_editor_imports(
    project: &Path,
    deadline: std::time::Instant,
    canceled: &Arc<AtomicBool>,
) -> Result<(), TestFailure> {
    let _span = tracing::info_span!(
        target: "acacia::test_runner",
        "test_prepare_editor_imports",
        project = %project.display(),
    )
    .entered();
    let control = acacia_import::ImportPreparationControl {
        deadline: Some(deadline),
        canceled: Arc::clone(canceled),
        worker: None,
        cache_retry: None,
    };
    let service = acacia_import::ProjectImportService::open_editor(
        project,
        acacia_import::RegistryValidationMode::Strict,
        control,
    )
    .map_err(import_failure)?;
    let cancellation = acacia_import::ImportBatchCancellation::from_flag(Arc::clone(canceled));
    let prepared = service.prepare_editor_target_with_cancellation(&cancellation, |_| {});
    let shutdown = service.shutdown();
    match (prepared, shutdown) {
        (Ok(_), Ok(())) => Ok(()),
        (Err(error), Ok(())) => Err(import_failure(error)),
        (Ok(_), Err(error)) => Err(import_failure(error)),
        (Err(error), Err(shutdown_error)) => {
            let mut failure = import_failure(error);
            failure.message = format!("{}; import worker shutdown: {shutdown_error}", failure.message);
            Err(failure)
        }
    }
}

fn import_failure(error: acacia_import::ImportFailure) -> TestFailure {
    if let Some(process) = error.process() {
        return process_failure(process.clone());
    }
    match error.kind() {
        acacia_import::ImportFailureKind::Canceled => TestFailure::new(FailureKind::Canceled, error.to_string()),
        acacia_import::ImportFailureKind::TimedOut => TestFailure::new(FailureKind::Timeout, error.to_string()),
        _ => setup(error),
    }
}

pub(crate) fn build_failure(error: acacia_build::error::BuildError) -> TestFailure {
    match error {
        acacia_build::error::BuildError::Process(error) => process_failure(error),
        other => setup(other),
    }
}

fn process_failure(error: acacia_process_supervisor::ProcessRunError) -> TestFailure {
    use acacia_process_supervisor::ProcessRunErrorKind;
    let kind = match error.kind {
        ProcessRunErrorKind::Canceled if error.cleanup_complete => FailureKind::Canceled,
        ProcessRunErrorKind::Deadline if error.cleanup_complete => FailureKind::Timeout,
        ProcessRunErrorKind::Spawn if error.cleanup_complete => FailureKind::Setup,
        _ => FailureKind::Infrastructure,
    };
    TestFailure::new(kind, error.to_string())
}

pub(crate) fn setup(error: impl std::fmt::Display) -> TestFailure {
    TestFailure::new(FailureKind::Setup, error.to_string())
}

fn play_image_failure(error: acacia_project::native_plugins::play_image::PlayImageBuildError) -> TestFailure {
    use acacia_project::native_plugins::play_image::PlayImageBuildError;
    match error {
        PlayImageBuildError::Process(error) => process_failure(error),
        other => setup(other),
    }
}

fn format_play_test_build_failure(status: impl std::fmt::Display, stderr: &str) -> TestFailure {
    let mut message = format!("project test image build exited with {status}: {}", stderr.trim());
    if let Some(note) = acacia_project::native_plugins::duplicate_global_allocator_note(stderr) {
        message.push_str("\n\n");
        message.push_str(note);
    }
    TestFailure::new(FailureKind::Setup, message)
}

fn native_build_failure(error: acacia_project::native_build::NativeBuildError) -> TestFailure {
    match error {
        acacia_project::native_build::NativeBuildError::Process(error) => process_failure(error),
        other => setup(other),
    }
}

#[cfg(test)]
#[path = "tests/build.rs"]
mod tests;
