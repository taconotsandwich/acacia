use std::{
    env,
    path::{Path, PathBuf},
};

use acacia_engine_packages::BundleArtifact;

use super::process::run_status;

pub(super) fn bundle_cargo_args(
    release: bool,
    cargo_features: &[String],
    artifacts: &[BundleArtifact],
) -> Vec<String> {
    let mut args = vec!["build".to_string()];
    if artifacts.contains(&BundleArtifact::EditorShell) {
        args.push("-p".to_string());
        args.push("acacia-editor-shell".to_string());
    }
    if artifacts.contains(&BundleArtifact::Launcher) {
        args.push("-p".to_string());
        args.push("acacia-launcher".to_string());
    }
    if artifacts.contains(&BundleArtifact::Cli) {
        args.push("-p".to_string());
        args.push("acacia-cli".to_string());
    }
    args.push("--no-default-features".to_string());
    if release {
        args.push("--release".to_string());
    }
    let mut features = Vec::new();
    if artifacts.contains(&BundleArtifact::EditorShell) {
        features.extend(
            cargo_features
                .iter()
                .map(|feature| format!("acacia-editor-shell/{feature}")),
        );
    }
    if artifacts.contains(&BundleArtifact::Cli) {
        features.push(format!(
            "acacia-cli/{}",
            cli_features_for_artifacts(artifacts).cargo_feature_set()
        ));
    }
    if !features.is_empty() {
        args.push("--features".to_string());
        args.push(features.join(","));
    }
    args
}

pub(super) fn build_bundle_bins(
    root: &Path,
    release: bool,
    cargo_features: &[String],
    import_features: &[String],
    artifacts: &[BundleArtifact],
) -> Result<(), String> {
    let args = bundle_cargo_args(release, cargo_features, artifacts);
    run_status(root, "cargo", &args)?;
    if requires_import_worker(artifacts) {
        let worker_args = import_worker_cargo_args(release, import_features);
        run_status(root, "cargo", &worker_args)?;
    }
    Ok(())
}

pub(super) fn import_worker_cargo_args(release: bool, import_features: &[String]) -> Vec<String> {
    let mut args = vec![
        "build".to_string(),
        "-p".to_string(),
        "acacia-import".to_string(),
        "--bin".to_string(),
        "acacia-import-worker".to_string(),
        "--no-default-features".to_string(),
    ];
    if release {
        args.push("--release".to_string());
    }
    let mut features = vec!["import-worker".to_string()];
    features.extend(import_features.iter().cloned());
    args.push("--features".to_string());
    args.push(features.join(","));
    args
}

fn requires_import_worker(artifacts: &[BundleArtifact]) -> bool {
    artifacts.contains(&BundleArtifact::Cli) || artifacts.contains(&BundleArtifact::EditorShell)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CliBundleFeatures {
    Desktop,
    BuildOnly,
}

impl CliBundleFeatures {
    fn cargo_feature_set(self) -> &'static str {
        match self {
            Self::Desktop => "full",
            Self::BuildOnly => "build",
        }
    }
}

fn cli_features_for_artifacts(artifacts: &[BundleArtifact]) -> CliBundleFeatures {
    if artifacts.contains(&BundleArtifact::EditorShell)
        || artifacts.contains(&BundleArtifact::Launcher)
        || artifacts.contains(&BundleArtifact::ManagedEditor)
    {
        CliBundleFeatures::Desktop
    } else {
        CliBundleFeatures::BuildOnly
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn import_worker_build_is_exact_and_feature_scoped() {
        assert_eq!(
            import_worker_cargo_args(
                true,
                &["acacia-core".to_string(), "acacia-rendering".to_string()]
            ),
            vec![
                "build",
                "-p",
                "acacia-import",
                "--bin",
                "acacia-import-worker",
                "--no-default-features",
                "--release",
                "--features",
                "import-worker,acacia-core,acacia-rendering",
            ]
        );
    }
}
