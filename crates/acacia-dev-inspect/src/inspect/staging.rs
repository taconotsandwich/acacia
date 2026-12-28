use std::{
    fs,
    path::{Path, PathBuf},
};

use acacia_core::SoftwareAdapterPolicy;
use acacia_project::{
    manifest::ProjectManifest,
    scaffold::{ScaffoldOptions, create_project},
};

pub(super) fn stage_inspection_project(
    id: &str,
    software_adapter_policy: SoftwareAdapterPolicy,
) -> Result<(tempfile::TempDir, PathBuf), String> {
    let staging = tempfile::tempdir().map_err(|err| format!("create isolated inspector project for {id}: {err}"))?;
    let project = staging.path().join(id);
    create_project(
        &project,
        id,
        ScaffoldOptions {
            force: false,
            template_id: id.to_string(),
            skip_git_init: true,
        },
    )
    .map_err(|err| format!("stage canonical sample {id}: {err}"))?;
    write_software_adapter_policy(id, &project, software_adapter_policy)?;
    build_staged_native_plugins(id, &project)?;
    Ok((staging, project))
}

fn write_software_adapter_policy(
    id: &str,
    project: &Path,
    software_adapter_policy: SoftwareAdapterPolicy,
) -> Result<(), String> {
    let manifest = ProjectManifest::load(project).map_err(|err| format!("stage canonical sample {id}: {err}"))?;
    if manifest.graphics.software_adapter == software_adapter_policy {
        return Ok(());
    }
    let manifest_path = acacia_project::manifest::find_project_manifest(project)
        .map_err(|err| format!("stage canonical sample {id}: {err}"))?;
    let text = fs::read_to_string(&manifest_path).map_err(|err| format!("stage canonical sample {id}: {err}"))?;
    let mut document = text
        .parse::<toml_edit::DocumentMut>()
        .map_err(|err| format!("stage canonical sample {id}: parse {}: {err}", manifest_path.display()))?;
    document["graphics"]["software_adapter"] = toml_edit::value(software_adapter_policy.as_str());
    fs::write(&manifest_path, document.to_string()).map_err(|err| format!("stage canonical sample {id}: {err}"))
}

/// Compile whatever native plugin crates the staged sample declares.
///
/// A sample whose gameplay lives in a Rust plugin cannot be inspected until its
/// dylib exists - the editor refuses to enter play without it - and the staging
/// directory is a fresh temporary copy every run, so there is never a prebuilt
/// artifact to inherit. This runs in the parent process on purpose: it is a cold
/// cargo build, far longer than the child inspector's timeout, and charging it to
/// the child would turn a slow compile into a spurious inspection failure.
/// Samples that declare no plugins do not pay for this.
fn build_staged_native_plugins(id: &str, project: &Path) -> Result<(), String> {
    let manifest = ProjectManifest::load(project).map_err(|err| format!("stage canonical sample {id}: {err}"))?;
    // The default role is the client, which is what the inspected editor plays.
    acacia_project::native_plugins::build_runtime_plugins(project, &manifest, Default::default(), &|| false)
        .map_err(|err| format!("stage canonical sample {id}: {err}"))?;
    Ok(())
}
