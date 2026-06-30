use std::{
    env,
    path::{Path, PathBuf},
};

use super::process::run_status;

pub(super) fn build_editor_shell(
    root: &Path,
    release: bool,
    cargo_features: &[String],
) -> Result<(), String> {
    let mut args = vec![
        "build".to_string(),
        "-p".to_string(),
        "acacia-editor-shell".to_string(),
        "--no-default-features".to_string(),
    ];
    if release {
        args.push("--release".to_string());
    }
    if !cargo_features.is_empty() {
        args.push("--features".to_string());
        args.push(cargo_features.join(","));
    }
    run_status(root, "cargo", &args)
}

pub(super) fn build_launcher_bin(root: &Path, release: bool) -> Result<(), String> {
    let mut args = vec![
        "build".to_string(),
        "-p".to_string(),
        "acacia-launcher".to_string(),
    ];
    if release {
        args.push("--release".to_string());
    }
    run_status(root, "cargo", &args)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum CliBundleFeatures {
    Desktop,
    HeadlessBuild,
}

impl CliBundleFeatures {
    fn cargo_feature_set(self) -> &'static str {
        match self {
            Self::Desktop => "full",
            Self::HeadlessBuild => "build",
        }
    }
}

pub(super) fn cli_bundle_cargo_args(
    release: bool,
    bundle_features: CliBundleFeatures,
) -> Vec<String> {
    let mut args = vec![
        "build".to_string(),
        "-p".to_string(),
        "acacia-cli".to_string(),
        "--no-default-features".to_string(),
    ];
    if release {
        args.push("--release".to_string());
    }
    args.push("--features".to_string());
    args.push(bundle_features.cargo_feature_set().to_string());
    args
}

pub(super) fn build_cli_bin(
    root: &Path,
    release: bool,
    bundle_features: CliBundleFeatures,
) -> Result<(), String> {
    let args = cli_bundle_cargo_args(release, bundle_features);
    run_status(root, "cargo", &args)
}

pub(super) fn cargo_target_dir(root: &Path) -> PathBuf {
    match env::var_os("CARGO_TARGET_DIR").map(PathBuf::from) {
        Some(path) if path.is_absolute() => path,
        Some(path) => root.join(path),
        None => root.join("target"),
    }
}

pub(super) fn binary_name(base: &str) -> String {
    if cfg!(windows) {
        format!("{base}.exe")
    } else {
        base.to_string()
    }
}
