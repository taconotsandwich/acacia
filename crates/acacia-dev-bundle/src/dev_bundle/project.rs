use std::path::{Path, PathBuf};

use acacia_build::{
    build::{build_project, BuildOptions, ImportRole},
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
) -> Result<BuiltApplication, String> {
    // The bundler runs from its own cargo profile, where the worker beside it
    // can be stale or missing; import with the worker this bundle ships.
    options.import_worker = Some(import_worker.to_path_buf());
    let target =
        TargetPlatform::detect_native_host().ok_or("tool applications require a desktop host")?;
    let output = build_project(
        &root.join(format!("crates/{name}-app")),
        if release {
            BuildProfile::Release
        } else {
            BuildProfile::Dev
        },
        target,
        ImportRole::Client,
        options,
    )
    .map_err(|error| error.to_string())?;
    let (executable, payload) = if target == TargetPlatform::MacOS {
        let contents = output.join(format!("{name}.app/Contents"));
        (
            contents.join("MacOS").join(name),
            contents.join("Resources"),
        )
    } else {
        let bundle = output.join(name);
        (bundle.join(name), bundle)
    };
    Ok(BuiltApplication {
        executable,
        payload,
    })
}

pub(super) fn validate_payload(payload: &Path) -> Result<(), String> {
    for required in [
        "data/runtime.bin",
        "data/catalog.bin",
        "data/worlds/main.bin",
    ] {
        let path = payload.join(required);
        if !path.is_file() {
            return Err(format!(
                "missing authored application asset: {}",
                path.display()
            ));
        }
    }
    Ok(())
}

pub(super) fn stage_payload(payload: &Path, destination: &Path) -> Result<(), String> {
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
