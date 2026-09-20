use std::path::{Path, PathBuf};

use acacia_build::{
    build::{build_project, BuildOptions, ImportRole},
    platform::{BuildProfile, TargetPlatform},
};
use acacia_project::native_plugin_features::NativePluginFeatures;

pub(super) struct BuiltEditor {
    pub executable: PathBuf,
    pub payload: PathBuf,
}

pub(super) fn build_editor(
    root: &Path,
    release: bool,
    features: &[String],
) -> Result<BuiltEditor, String> {
    let target =
        TargetPlatform::detect_native_host().ok_or("editor projects require a desktop host")?;
    let options = BuildOptions {
        native_plugin_features: [(
            "editor-app".to_owned(),
            NativePluginFeatures {
                default_features: false,
                features: features.to_vec(),
            },
        )]
        .into(),
        ..Default::default()
    };
    let output = build_project(
        &root.join("crates/acacia-editor-app"),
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
        let contents = output.join("acacia-editor.app/Contents");
        (
            contents.join("MacOS/acacia-editor"),
            contents.join("Resources"),
        )
    } else {
        let bundle = output.join("acacia-editor");
        (bundle.join("acacia-editor"), bundle)
    };
    Ok(BuiltEditor {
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
                "missing authored editor application asset: {}",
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
