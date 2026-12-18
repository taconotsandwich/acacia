use std::path::{Path, PathBuf};

use super::BundleError;
use acacia_asset::RuntimeRole;
use acacia_build::{
    build::{BuildOptions, build_project},
    platform::{BuildProfile, TargetPlatform},
};

pub(super) struct BuiltApplication {
    pub executable: PathBuf,
    pub payload: PathBuf,
}

pub(super) fn build_application(
    root: &Path,
    name: &str,
    release: bool,
    import_worker: &Path,
    mut options: BuildOptions,
) -> Result<BuiltApplication, BundleError> {
    // The bundler runs from its own cargo profile, where the worker beside it
    // can be stale or missing; import with the worker this bundle ships.
    options.import_worker = Some(import_worker.to_path_buf());
    let target = TargetPlatform::detect_native_host().ok_or(BundleError::DesktopHostRequired)?;
    let profile = if release {
        BuildProfile::Release
    } else {
        BuildProfile::Dev
    };
    options.bundle_dir = Some(application_bundle_dir(root, name, target, profile));
    let output = build_project(
        &root.join(format!("crates/{name}-app")),
        profile,
        target,
        RuntimeRole::Client,
        options,
    )?;
    let (executable, payload) = if target == TargetPlatform::MacOS {
        let contents = output.join(format!("{name}.app/Contents"));
        (contents.join("MacOS").join(name), contents.join("Resources"))
    } else {
        let bundle = output.join(name);
        (bundle.join(name), bundle)
    };
    Ok(BuiltApplication { executable, payload })
}

/// Where a tool application's app bundle is made: beside the staged bundle
/// rather than in its project's `builds/`.
pub(super) fn application_bundle_dir(
    root: &Path,
    name: &str,
    target: TargetPlatform,
    profile: BuildProfile,
) -> PathBuf {
    super::app_stage_dir(root)
        .join(format!("{name}-app"))
        .join(target.as_str())
        .join(profile.cargo_profile())
}

pub(super) fn validate_payload(payload: &Path) -> Result<(), BundleError> {
    for required in ["data/runtime.bin", "data/catalog.bin", "data/worlds/main.bin"] {
        let path = payload.join(required);
        if !path.is_file() {
            return Err(BundleError::MissingApplicationAsset { path });
        }
    }
    Ok(())
}

pub(super) fn stage_payload(payload: &Path, destination: &Path) -> Result<(), BundleError> {
    validate_payload(payload)?;
    super::file_ops::copy_dir_contents(&payload.join("data"), &destination.join("data"))?;
    if payload.join("scripts").is_dir() {
        super::file_ops::copy_dir_contents(&payload.join("scripts"), &destination.join("scripts"))?;
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn fixture_payload(root: &Path) -> PathBuf {
    let payload = root.join("authored-editor");
    for file in [
        "data/runtime.bin",
        "data/catalog.bin",
        "data/worlds/main.bin",
        "scripts/editor.bin",
    ] {
        let path = payload.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, file.as_bytes()).unwrap();
    }
    payload
}
