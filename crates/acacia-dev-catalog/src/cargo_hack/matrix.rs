use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CargoHackMatrixError {
    UnclassifiedPackage { package: String },
}

impl fmt::Display for CargoHackMatrixError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnclassifiedPackage { package } => {
                write!(f, "feature coverage has no platform classification for {package}")
            }
        }
    }
}

impl std::error::Error for CargoHackMatrixError {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Target {
    Linux,
    Macos,
    Windows,
    Bare,
}

impl Target {
    pub fn triple(self) -> &'static str {
        match self {
            Self::Linux => "x86_64-unknown-linux-gnu",
            Self::Macos => "aarch64-apple-darwin",
            Self::Windows => "x86_64-pc-windows-gnu",
            Self::Bare => "aarch64-unknown-none",
        }
    }
}

pub struct Package<'a> {
    pub name: &'a str,
    pub features: &'a BTreeMap<String, Vec<String>>,
    pub library: bool,
}

pub struct Check {
    pub target: Target,
    pub args: Vec<String>,
    pub mode: &'static str,
}

pub fn package_checks(package: &Package<'_>) -> Result<Vec<Check>, CargoHackMatrixError> {
    let mut checks = Vec::new();
    let windows = super::platforms::supports_windows(package.name)?;
    for target in [Target::Linux, Target::Macos, Target::Windows]
        .into_iter()
        .filter(|target| windows || *target != Target::Windows)
    {
        checks.push(each_feature(package, target));
        let selected = super::selections::desktop(package.name, target);
        if selected.len() >= 2 {
            checks.push(selected_check(package, target, &selected, true));
        }
    }
    if let Some(selected) = super::selections::bare(package.name) {
        checks.push(selected_check(package, Target::Bare, selected, false));
        if selected.len() >= 2 {
            checks.push(selected_check(package, Target::Bare, selected, true));
        }
    }
    Ok(checks)
}

fn selected_check(package: &Package<'_>, target: Target, selected: &[&str], powerset: bool) -> Check {
    // Unknown selections are deliberately passed through: cargo-hack reports a
    // stale declaration instead of quietly shrinking the supported matrix.
    let mut args = base_args(package, target);
    if selected.is_empty() {
        args.push("--no-default-features".to_owned());
        return Check {
            target,
            args,
            mode: "baseline",
        };
    }
    args.push(
        if powerset {
            "--feature-powerset"
        } else {
            "--each-feature"
        }
        .to_owned(),
    );
    args.extend(["--include-features".to_owned(), selected.join(",")]);
    args.push("--exclude-all-features".to_owned());
    if package.features.contains_key("default") {
        args.extend(["--exclude-features".to_owned(), "default".to_owned()]);
    }
    if powerset {
        args.extend(["--depth".to_owned(), "2".to_owned()]);
        if package.name == "acacia-runtime" {
            args.extend([
                "--mutually-exclusive-features".to_owned(),
                "native-plugin-dylib,native-plugin-embedded".to_owned(),
            ]);
        }
    }
    Check {
        target,
        args,
        mode: if powerset { "pairs" } else { "each" },
    }
}

fn each_feature(package: &Package<'_>, target: Target) -> Check {
    let mut args = base_args(package, target);
    args.push("--each-feature".to_owned());
    let excluded = package
        .features
        .keys()
        .filter(|feature| target == Target::Windows && windows_unsupported(package, feature, &mut BTreeSet::new()))
        .cloned()
        .collect::<Vec<_>>();
    if !excluded.is_empty() {
        args.extend(["--exclude-features".to_owned(), excluded.join(",")]);
    }
    // The runtime deliberately rejects the two native plugin products together.
    // This affects all-features only; both products still get individual checks.
    if package.name == "acacia-runtime" {
        args.push("--exclude-all-features".to_owned());
    }
    Check {
        target,
        args,
        mode: "each",
    }
}

/// The packages whose Linux feature checks deny warnings. Each joined once its
/// rows had been measured and their warnings fixed, so a feature set that
/// leaves code unused or unreachable fails its row instead of passing.
const DENY_WARNINGS: &[&str] = &[
    "acacia-animation2d-editor",
    "acacia-animation3d-editor",
    "acacia-behavior-editor",
    "acacia-rendering3d-shader-aot",
    "acacia-rendering3d-editor",
    "acacia-rendering-editor",
    "acacia-audio",
    "acacia-audio-core",
    "acacia-audio-codec",
    "acacia-audio-dsp",
    "acacia-audio-effects",
    "acacia-audio-spatial",
    "acacia-audio-clock",
    "acacia-audio-capture-api",
    "acacia-audio-analysis",
    "acacia-audio-pcm",
    "acacia-audio-voice",
    "acacia-audio-source-graph",
    "acacia-audio-midi",
    "acacia-audio-mixer",
    "acacia-audio-capture",
    "acacia-audio-io",
    "acacia-audio-event-model",
    "acacia-audio-bank",
    "acacia-audio-midi-io",
    "acacia-audio-mixer-control",
    "acacia-audio-ffi",
    "acacia-audio-device",
    "acacia-audio-event",
    "acacia-audio-authoring-editor",
    "acacia-audio-workspace-editor",
    "acacia-audio-media-editor",
    "acacia-audio-mixer-editor",
    "acacia-audio-monitor-editor",
    "acacia-audio-session-editor",
    "acacia-audio-spatial-editor",
    "acacia-editor",
    "acacia-editor-ui",
    "acacia-ui-editor",
    "acacia-import",
    "acacia-import-core",
    "acacia-graph-import",
    "acacia-rendering-import",
    "acacia-animation2d-import",
    "acacia-animation3d-import",
    "acacia-audio-import",
    "acacia-rendering2d-import",
    "acacia-rendering3d-import",
    "acacia-terrain3d-import",
    "acacia-tilemap2d-import",
    "acacia-tilemap3d-import",
    "acacia-ui-import",
    "acacia-video-import",
    "acacia-persistence-editor",
    "acacia-video-editor",
    "acacia-navigation-core-editor",
    "acacia-input-editor",
    "acacia-window-editor",
    "acacia-zone-editor",
];

fn base_args(package: &Package<'_>, target: Target) -> Vec<String> {
    let mut args: Vec<String> = [
        "hack",
        "check",
        "--no-dev-deps",
        "-p",
        package.name,
        if package.library { "--lib" } else { "--bins" },
        "--target",
        target.triple(),
    ]
    .map(str::to_owned)
    .into();
    // Cargo applies the wrapper only to workspace members, including when
    // third-party dependencies come from vendor paths rather than a registry.
    if target == Target::Linux && DENY_WARNINGS.contains(&package.name) {
        args.extend([
            "--config".to_owned(),
            r#"build.rustc-workspace-wrapper=".config/cargo/deny-warnings""#.to_owned(),
        ]);
    }
    // cargo-hack adds a fixed feature to every run, the baseline included.
    if let Some(backend) = linux_backend(package.name).filter(|_| target == Target::Linux) {
        args.extend(["--features".to_owned(), backend.to_owned()]);
    }
    args
}

// winit refuses to build on Linux without a display backend, so the crates
// that reach it with default features off keep one on in every Linux check.
fn linux_backend(package: &str) -> Option<&'static str> {
    match package {
        "acacia-winit" => Some("x11"),
        "acacia-runtime" => Some("linux-x11"),
        _ => None,
    }
}

fn windows_unsupported(package: &Package<'_>, feature: &str, seen: &mut BTreeSet<String>) -> bool {
    if !seen.insert(feature.to_owned()) {
        return false;
    }
    let leaf = feature.rsplit('/').next().unwrap_or(feature);
    if leaf == "authoring" || leaf.ends_with("-authoring") || leaf == "editor-host" {
        return true;
    }
    if (package.name == "acacia-engine-identity" && feature == "capture")
        || (matches!(package.name, "acacia-boot" | "acacia-boot-linkcheck") && feature == "desktop")
    {
        return true;
    }
    package
        .features
        .get(feature)
        .is_some_and(|edges| edges.iter().any(|edge| windows_unsupported(package, edge, seen)))
}
