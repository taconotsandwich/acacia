use std::{
    ffi::{OsStr, OsString},
    fmt,
    path::Path,
    process::{Command, Output},
};

use serde::Deserialize;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct Version {
    major: u32,
    minor: u32,
    patch: u32,
}

impl Version {
    fn parse(value: &str, label: &str) -> Result<Self, String> {
        let parts = value.split('.').collect::<Vec<_>>();
        let [major, minor, patch] = parts.as_slice() else {
            return Err(format!(
                "{label} must contain exactly three numeric components, found `{value}`"
            ));
        };
        Ok(Self {
            major: parse_component(major, label, value)?,
            minor: parse_component(minor, label, value)?,
            patch: parse_component(patch, label, value)?,
        })
    }
}

impl fmt::Display for Version {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

fn parse_component(component: &str, label: &str, value: &str) -> Result<u32, String> {
    component
        .parse()
        .map_err(|_| format!("{label} must be numeric, found `{value}`"))
}

#[derive(Debug, Deserialize)]
struct RustToolchainFile {
    toolchain: RustToolchain,
}

#[derive(Debug, Deserialize)]
struct RustToolchain {
    channel: String,
    #[serde(default)]
    targets: Vec<String>,
    #[serde(default)]
    components: Vec<String>,
}

/// Every triple `acacia_build::TargetPlatform::rust_target` can name. acacia-dev
/// does not depend on acacia-build, so the list is mirrored here and held to that
/// authority by `pin_formats_deserialize_expected_fields`.
const REQUIRED_RUST_TARGETS: &[&str] = &[
    "aarch64-apple-darwin",
    "aarch64-apple-ios",
    "aarch64-apple-ios-sim",
    "aarch64-linux-android",
    "wasm32-unknown-unknown",
    "x86_64-pc-windows-gnu",
    "x86_64-unknown-linux-gnu",
];

const REQUIRED_RUST_COMPONENTS: &[&str] = &["clippy", "rustfmt", "llvm-tools-preview"];

#[derive(Debug, Deserialize)]
struct GlobalJson {
    sdk: DotnetSdk,
}

#[derive(Debug, Deserialize)]
struct DotnetSdk {
    version: String,
    #[serde(rename = "rollForward")]
    roll_forward: String,
    #[serde(rename = "allowPrerelease")]
    allow_prerelease: bool,
}

#[derive(Debug, Deserialize)]
struct WorkspaceManifest {
    workspace: Workspace,
}

#[derive(Debug, Deserialize)]
struct Workspace {
    package: WorkspacePackage,
}

#[derive(Debug, Deserialize)]
struct WorkspacePackage {
    #[serde(rename = "rust-version")]
    rust_version: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct ToolchainPins {
    rust: Version,
    dotnet: Version,
}

impl ToolchainPins {
    fn load(root: &Path) -> Result<Self, String> {
        let rust_path = root.join("rust-toolchain.toml");
        let rust_file = read_text(&rust_path)?;
        let rust_config: RustToolchainFile = toml::from_str(&rust_file)
            .map_err(|error| format!("parse {}: {error}", rust_path.display()))?;
        let rust = Version::parse(
            &rust_config.toolchain.channel,
            "rust-toolchain.toml channel",
        )?;
        require_pinned_entries(
            &rust_path,
            "targets",
            REQUIRED_RUST_TARGETS,
            &rust_config.toolchain.targets,
        )?;
        require_pinned_entries(
            &rust_path,
            "components",
            REQUIRED_RUST_COMPONENTS,
            &rust_config.toolchain.components,
        )?;

        let manifest_path = root.join("Cargo.toml");
        let manifest_text = read_text(&manifest_path)?;
        let manifest: WorkspaceManifest = toml::from_str(&manifest_text)
            .map_err(|error| format!("parse {}: {error}", manifest_path.display()))?;
        let workspace_rust = Version::parse(
            &manifest.workspace.package.rust_version,
            "workspace rust-version",
        )?;
        if workspace_rust != rust {
            return Err(format!(
                "workspace rust-version {workspace_rust} does not match rust-toolchain.toml pin {rust}"
            ));
        }

        let dotnet_path = root.join("global.json");
        let dotnet_file = read_text(&dotnet_path)?;
        let dotnet_config: GlobalJson = serde_json::from_str(&dotnet_file)
            .map_err(|error| format!("parse {}: {error}", dotnet_path.display()))?;
        if dotnet_config.sdk.roll_forward != "disable" {
            return Err(format!(
                "{} must set sdk.rollForward to `disable`, found `{}`",
                dotnet_path.display(),
                dotnet_config.sdk.roll_forward
            ));
        }
        if dotnet_config.sdk.allow_prerelease {
            return Err(format!(
                "{} must set sdk.allowPrerelease to false",
                dotnet_path.display()
            ));
        }
        let dotnet = Version::parse(&dotnet_config.sdk.version, "global.json SDK version")?;

        Ok(Self { rust, dotnet })
    }
}

pub(crate) fn check(args: Vec<String>) -> Result<(), String> {
    if !args.is_empty() {
        return Err("usage: just check toolchain".to_string());
    }
    let root = super::workspace_root()?;
    let pins = ToolchainPins::load(&root)?;
    crate::cargo_hack::require_version(&root, |command| {
        crate::verify::run_captured_command(command, None, crate::verify::VERIFIER_HELPER_TIMEOUT)
    })?;

    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| OsString::from("rustc"));
    let rustc_output = command_output(&root, &rustc, &["--version"])?;
    let active_rust = parse_rustc_output(&rustc_output)?;
    if active_rust != pins.rust {
        return Err(format!(
            "active rustc {active_rust} does not match rust-toolchain.toml pin {}",
            pins.rust
        ));
    }

    let dotnet_output = command_output(&root, OsStr::new("dotnet"), &["--version"])?;
    let active_dotnet = Version::parse(dotnet_output.trim(), "active dotnet SDK version")?;
    if active_dotnet != pins.dotnet {
        return Err(format!(
            "active dotnet SDK {active_dotnet} does not match global.json exact pin {}",
            pins.dotnet
        ));
    }

    println!("active toolchains satisfy pins: rustc {active_rust}, dotnet SDK {active_dotnet}");
    println!(
        "rust-toolchain.toml pins all {} required targets and {} required components",
        REQUIRED_RUST_TARGETS.len(),
        REQUIRED_RUST_COMPONENTS.len()
    );
    Ok(())
}

fn require_pinned_entries(
    path: &Path,
    field: &str,
    required: &[&str],
    pinned: &[String],
) -> Result<(), String> {
    let missing = required
        .iter()
        .copied()
        .filter(|entry| !pinned.iter().any(|value| value == entry))
        .collect::<Vec<_>>();
    if missing.is_empty() {
        return Ok(());
    }
    Err(format!(
        "{} must pin {field} {}; without them the pinned toolchain silently loses the \
         prerequisites the cross builds and coverage gates depend on",
        path.display(),
        missing.join(", ")
    ))
}

fn read_text(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|error| format!("read {}: {error}", path.display()))
}

fn command_output(root: &Path, program: &OsStr, args: &[&str]) -> Result<String, String> {
    let output = Command::new(program)
        .current_dir(root)
        .args(args)
        .output()
        .map_err(|error| format!("failed to start {program:?}: {error}"))?;
    successful_stdout(program, output)
}

fn successful_stdout(program: &OsStr, output: Output) -> Result<String, String> {
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "{program:?} version check failed with {}: {}",
            output.status,
            stderr.trim()
        ));
    }
    String::from_utf8(output.stdout)
        .map_err(|error| format!("{program:?} version output was not UTF-8: {error}"))
}

fn parse_rustc_output(output: &str) -> Result<Version, String> {
    let mut words = output.split_whitespace();
    if words.next() != Some("rustc") {
        return Err(format!(
            "unexpected rustc version output `{}`",
            output.trim()
        ));
    }
    let version = words.next().ok_or_else(|| {
        format!(
            "rustc version output omitted a version: `{}`",
            output.trim()
        )
    })?;
    Version::parse(version, "active rustc version")
}

#[cfg(test)]
#[path = "tests/toolchain/mod.rs"]
mod tests;
