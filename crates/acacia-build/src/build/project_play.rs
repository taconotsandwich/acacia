use std::path::{Path, PathBuf};

use acacia_asset::RuntimeRole;
use acacia_project::native_plugins::{
    ResolvedNativePlugin,
    play_image::{ProjectImageBuild, ProjectImageBuildOptions, ProjectTestImage, ScriptImageMode},
};
use acacia_script_fields::ScriptReferenceFieldRegistry;
use acacia_script_manifest::{ScriptManifestJson, ZoneSchemaJson};

use super::{BuildError, cargo_jobs::apply_cargo_build_settings, runtime_toolchain::configure_runtime_build_env};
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
    role: RuntimeRole,
) -> Result<ProjectScriptManifest, BuildError> {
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
            role,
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
    .map_err(BuildError::from)?;
    let mut command = build.command()?;
    apply_cargo_build_settings(&mut command);
    configure_runtime_build_env(target, target_triple, &mut command)?;
    let output = ctx.run_command(&mut command, "build project script inspection")?;
    if !output.status.success() {
        return Err(crate::error::HostBuildError::ProjectScriptInspectionNonZeroExit {
            status: output.status,
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        }
        .into());
    }
    let image = build
        .publish(ctx.process_deadline, &should_cancel)
        .map_err(BuildError::from)?;
    let bytes = std::fs::read(&image.manifest)?;
    let document: ScriptManifestJson =
        serde_json::from_slice(&bytes).map_err(crate::error::HostBuildError::ParseProjectScriptManifest)?;
    let reference_fields = acacia_script_host::manifest_json::document_script_reference_fields(&document)?;
    Ok(ProjectScriptManifest {
        document: image.manifest,
        reference_fields,
        zone_schemas: document.zone_schemas,
    })
}
