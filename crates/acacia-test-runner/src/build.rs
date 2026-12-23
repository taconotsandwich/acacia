use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use crate::{TestBuildRequest, TestImage, TestRuntime, TestTarget};
use acacia_asset::RuntimeRole;
use acacia_project::{
    manifest::ProjectManifest,
    native_plugins::{
        build_plugin_library,
        play_image::{ProjectImageBuild, ProjectImageBuildOptions, ProjectTestImage, ScriptImageMode},
        resolve_native_plugins,
    },
};
use acacia_test::{FailureKind, TestFailure, TestHost};

pub fn project_image(
    project: &Path,
    request: TestBuildRequest,
    overrides: &acacia_build::EnvOverrides,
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
        use acacia_build::{BuildOptions, TargetPlatform};
        let target = match request.target {
            TestTarget::Native => {
                TargetPlatform::detect_native_host().ok_or_else(|| setup("no native Player target is available"))?
            }
            TestTarget::Web => TargetPlatform::Web,
            TestTarget::Android => TargetPlatform::Android,
            TestTarget::IosSimulator => TargetPlatform::IosSimulator,
        };
        let (profile, managed_mode) = player_runtime(target, request.runtime)?;
        let build = acacia_build::build::build_packaged_project_tests(
            project,
            acacia_build::build::TestPlayerBuildOptions {
                target,
                profile,
                options: BuildOptions {
                    managed_mode,
                    overrides: overrides.clone(),
                    ..Default::default()
                },
            },
            canceled,
            deadline,
        )
        .map_err(build_failure)?;
        return Ok(TestImage {
            target: request.target,
            artifact: build.product_path,
            executable: build.executable,
            bundle_id: build.bundle_id,
        });
    }
    let manifest = ProjectManifest::load(project).map_err(setup)?;
    // Prepare the editor import target before compiling or publishing the
    // native discovery image so discovery and App sessions mount current
    // editor outputs (and never fail on an absent target manifest).
    prepare_editor_imports(project, deadline, canceled)?;
    // Run declared native build steps once per test image before C# test compilation.
    acacia_project::native_build::run_host_dev_native_build_steps(
        project,
        &manifest.build.native,
        Some(deadline),
        &should_cancel,
    )
    .map_err(native_build_failure)?;
    // The managed helper selects only the project's managed packages and is a
    // no-op for a project with no managed entry assembly.
    acacia_build::build::compile_managed_project_tests(project, canceled, deadline).map_err(build_failure)?;
    if canceled.load(Ordering::Acquire) {
        return Err(TestFailure::new(FailureKind::Canceled, "test build canceled"));
    }
    let plugins = resolve_native_plugins(project, &manifest, Some(deadline), &should_cancel)
        .map_err(|error| build_failure(error.into()))?;
    // The image loads these when it starts, as Play does.
    for plugin in plugins.iter().filter(|plugin| !plugin.links_script_api) {
        build_plugin_library(project, plugin, Some(deadline), &should_cancel)
            .map_err(|error| build_failure(error.into()))?;
    }
    let plugins = plugins
        .into_iter()
        .filter(|plugin| plugin.needs_script_host(true))
        .collect::<Vec<_>>();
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
    let build = ProjectImageBuild::generate(
        project,
        &plugins,
        ProjectImageBuildOptions {
            target: None,
            release: false,
            role: RuntimeRole::Client,
            mode: ScriptImageMode::Play,
            tests,
        },
        Some(deadline),
        &should_cancel,
    )
    .map_err(play_image_failure)?;
    let output = acacia_process_supervisor::run_captured(
        &mut build.command().map_err(play_image_failure)?,
        "project test build",
        Some(deadline),
        &should_cancel,
    )
    .map_err(process_failure)?;
    if !output.status.success() {
        return Err(TestFailure::new(
            FailureKind::Setup,
            format!(
                "project test build failed ({}):\n{}",
                output.status,
                String::from_utf8_lossy(&output.stderr)
            ),
        ));
    }
    build
        .publish(Some(deadline), &should_cancel)
        .map(|image| TestImage::native(image.executable))
        .map_err(play_image_failure)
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

fn native_build_failure(error: acacia_project::native_build::NativeBuildError) -> TestFailure {
    match error {
        acacia_project::native_build::NativeBuildError::Process(error) => process_failure(error),
        other => setup(other),
    }
}

#[cfg(test)]
#[path = "tests/build.rs"]
mod tests;
