use std::path::{Path, PathBuf};

use acacia_project::native_plugins::{
    play_image::{ProjectImageBuild, ScriptImageMode},
    ResolvedNativePlugin,
};
use acacia_script_manifest::ScriptManifestJson;
use acacia_scripting_core::ScriptReferenceFieldRegistry;

use super::{
    cargo_jobs::append_explicit_jobs, runtime_toolchain::configure_runtime_build_env, CliError,
};
use crate::platform::TargetPlatform;

pub(super) struct ProjectScriptManifest {
    pub(super) document: PathBuf,
    pub(super) reference_fields: ScriptReferenceFieldRegistry,
}

pub(super) fn inspect_project_scripts(
    project_root: &Path,
    plugins: &[ResolvedNativePlugin],
    target: TargetPlatform,
    target_triple: &str,
    release: bool,
    server: bool,
) -> Result<ProjectScriptManifest, CliError> {
    let build = ProjectImageBuild::generate(
        project_root,
        plugins,
        Some(target_triple),
        release,
        server,
        ScriptImageMode::Inspection,
    )
    .map_err(CliError::Other)?;
    let mut command = build.command();
    append_explicit_jobs(&mut command);
    configure_runtime_build_env(target, target_triple, &mut command)?;
    let status = command.status()?;
    if !status.success() {
        return Err(CliError::Other(format!(
            "project script inspection failed to build ({status})"
        )));
    }
    let image = build.publish().map_err(CliError::Other)?;
    let bytes = std::fs::read(&image.manifest)?;
    let document: ScriptManifestJson = serde_json::from_slice(&bytes)
        .map_err(|error| CliError::Other(format!("invalid project script manifest: {error}")))?;
    let reference_fields =
        acacia_script_rs::document_script_reference_fields(&document).map_err(CliError::Other)?;
    Ok(ProjectScriptManifest {
        document: image.manifest,
        reference_fields,
    })
}
