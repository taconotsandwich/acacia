use std::path::{Path, PathBuf};

use acacia_project::native_plugins::{
    ResolvedNativePlugin,
    play_image::{ProjectImageBuild, ProjectImageBuildOptions, ProjectTestImage, ScriptImageMode},
};
use acacia_script_fields::ScriptReferenceFieldRegistry;
use acacia_script_manifest::{ScriptManifestJson, ZoneSchemaJson};

use super::{CliError, cargo_jobs::apply_cargo_build_settings, runtime_toolchain::configure_runtime_build_env};
use crate::platform::TargetPlatform;

pub(super) struct ProjectScriptManifest {
    pub(super) document: PathBuf,
    pub(super) reference_fields: ScriptReferenceFieldRegistry,
    pub(super) zone_schemas: Vec<ZoneSchemaJson>,
}

pub(super) fn inspect_project_scripts(
    ctx: &super::BuildContext,
    project_root: &Path,
    plugins: &[ResolvedNativePlugin],
    target: TargetPlatform,
    target_triple: &str,
    server: bool,
) -> Result<ProjectScriptManifest, CliError> {
    let should_cancel = || {
        ctx.process_cancellation
            .as_ref()
            .is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire))
    };
    let build = ProjectImageBuild::generate(
        project_root,
        plugins,
        ProjectImageBuildOptions {
            target: Some(target_triple),
            release: false,
            server,
            mode: ScriptImageMode::Inspection,
            tests: if ctx.test_host.is_some() {
                ProjectTestImage::App
            } else {
                ProjectTestImage::None
            },
        },
        ctx.process_deadline,
        &should_cancel,
    )
    .map_err(CliError::from)?;
    let mut command = build.command()?;
    apply_cargo_build_settings(&mut command);
    configure_runtime_build_env(target, target_triple, &mut command)?;
    let output = ctx.run_command(&mut command, "build project script inspection")?;
    if !output.status.success() {
        return Err(CliError::Other(format!(
            "project script inspection failed to build ({}): {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        )));
    }
    let image = build
        .publish(ctx.process_deadline, &should_cancel)
        .map_err(CliError::from)?;
    let bytes = std::fs::read(&image.manifest)?;
    let document: ScriptManifestJson = serde_json::from_slice(&bytes)
        .map_err(|error| CliError::Other(format!("invalid project script manifest: {error}")))?;
    let reference_fields = acacia_script_rs::document_script_reference_fields(&document)
        .map_err(|error| CliError::Other(error.to_string()))?;
    Ok(ProjectScriptManifest {
        document: image.manifest,
        reference_fields,
        zone_schemas: document.zone_schemas,
    })
}
