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

    fn feature_band(self) -> u32 {
        self.patch / 100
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
}

#[derive(Debug, Deserialize)]
struct GlobalJson {
    sdk: DotnetSdk,
}

#[derive(Debug, Deserialize)]
struct DotnetSdk {
    version: String,
    #[serde(rename = "rollForward")]
    roll_forward: String,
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
        if dotnet_config.sdk.roll_forward != "latestPatch" {
            return Err(format!(
                "{} must set sdk.rollForward to `latestPatch`, found `{}`",
                dotnet_path.display(),
                dotnet_config.sdk.roll_forward
            ));
        }
        let dotnet = Version::parse(&dotnet_config.sdk.version, "global.json SDK version")?;

        Ok(Self { rust, dotnet })
    }
}

pub(crate) fn check(args: Vec<String>) -> Result<(), String> {
    if !args.is_empty() {
        return Err("usage: just toolchain-check".to_string());
    }
    let root = super::workspace_root()?;
    let pins = ToolchainPins::load(&root)?;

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
    if !satisfies_latest_patch(active_dotnet, pins.dotnet) {
        return Err(format!(
            "active dotnet SDK {active_dotnet} does not satisfy global.json latestPatch pin {}",
            pins.dotnet
        ));
    }

    println!("active toolchains satisfy pins: rustc {active_rust}, dotnet SDK {active_dotnet}");
    Ok(())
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

fn satisfies_latest_patch(active: Version, pinned: Version) -> bool {
    active.major == pinned.major
        && active.minor == pinned.minor
        && active.feature_band() == pinned.feature_band()
        && active.patch >= pinned.patch
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_requires_three_numeric_components() {
        assert!(Version::parse("1.94", "test version").is_err());
        assert!(Version::parse("1.94.stable", "test version").is_err());
        assert_eq!(
            Version::parse("1.94.1", "test version").unwrap(),
            Version {
                major: 1,
                minor: 94,
                patch: 1,
            }
        );
    }

    #[test]
    fn rustc_output_resolves_the_active_version() {
        assert_eq!(
            parse_rustc_output("rustc 1.94.1 (e408947bf 2026-03-25)").unwrap(),
            Version {
                major: 1,
                minor: 94,
                patch: 1,
            }
        );
        assert!(parse_rustc_output("cargo 1.94.1").is_err());
    }

    #[test]
    fn latest_patch_accepts_exact_and_newer_servicing_patches() {
        let pinned = Version::parse("10.0.302", "pin").unwrap();
        assert!(satisfies_latest_patch(
            Version::parse("10.0.302", "active").unwrap(),
            pinned
        ));
        assert!(satisfies_latest_patch(
            Version::parse("10.0.399", "active").unwrap(),
            pinned
        ));
    }

    #[test]
    fn latest_patch_rejects_older_patches_and_other_feature_bands() {
        let pinned = Version::parse("10.0.302", "pin").unwrap();
        for active in ["10.0.301", "10.0.400", "10.1.302", "11.0.302"] {
            assert!(!satisfies_latest_patch(
                Version::parse(active, "active").unwrap(),
                pinned
            ));
        }
    }

    #[test]
    fn pin_formats_deserialize_expected_fields() {
        let rust: RustToolchainFile = toml::from_str(
            "[toolchain]\nchannel = \"1.94.1\"\nprofile = \"minimal\"\ncomponents = [\"clippy\"]\ntargets = [\"wasm32-unknown-unknown\"]\n",
        )
        .unwrap();
        assert_eq!(rust.toolchain.channel, "1.94.1");

        let dotnet: GlobalJson =
            serde_json::from_str(r#"{"sdk":{"version":"10.0.302","rollForward":"latestPatch"}}"#)
                .unwrap();
        assert_eq!(dotnet.sdk.version, "10.0.302");
        assert_eq!(dotnet.sdk.roll_forward, "latestPatch");
    }

    #[test]
    fn command_rejects_arguments_before_probing() {
        assert_eq!(
            check(vec!["unexpected".to_string()]),
            Err("usage: just toolchain-check".to_string())
        );
    }
}
