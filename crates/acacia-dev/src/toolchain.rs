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
        assert_eq!(rust.toolchain.components, ["clippy"]);
        assert_eq!(rust.toolchain.targets, ["wasm32-unknown-unknown"]);

        let dotnet: GlobalJson =
            serde_json::from_str(r#"{"sdk":{"version":"10.0.302","rollForward":"latestPatch"}}"#)
                .unwrap();
        assert_eq!(dotnet.sdk.version, "10.0.302");
        assert_eq!(dotnet.sdk.roll_forward, "latestPatch");

        let path = Path::new("rust-toolchain.toml");
        let missing_target = require_pinned_entries(
            path,
            "targets",
            REQUIRED_RUST_TARGETS,
            &rust.toolchain.targets,
        )
        .unwrap_err();
        assert!(
            missing_target.contains("x86_64-pc-windows-gnu")
                && missing_target.contains("aarch64-linux-android")
                && !missing_target.contains("wasm32-unknown-unknown"),
            "missing-target failure must name exactly the absent triples: {missing_target}"
        );
        let missing_component = require_pinned_entries(
            path,
            "components",
            REQUIRED_RUST_COMPONENTS,
            &rust.toolchain.components,
        )
        .unwrap_err();
        assert!(
            missing_component.contains("llvm-tools-preview")
                && missing_component.contains("rustfmt")
                && !missing_component.contains("clippy"),
            "missing-component failure must name exactly the absent components: {missing_component}"
        );

        let authority = platform_rust_targets();
        for target in &authority {
            assert!(
                REQUIRED_RUST_TARGETS.contains(&target.as_str()),
                "acacia-build builds `{target}` but the pin requirement omits it"
            );
        }
        assert!(
            authority.contains(&"wasm32-unknown-unknown".to_string()),
            "the web platform must still carry the wasm32 triple the isolation steps build"
        );

        ToolchainPins::load(&repo_root()).expect("checked-in pins satisfy their own requirements");
    }

    fn repo_root() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(Path::parent)
            .expect("workspace root")
            .to_path_buf()
    }

    fn platform_rust_targets() -> Vec<String> {
        let path = repo_root().join("crates/acacia-build/src/platform.rs");
        let source = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
        let syntax = syn::parse_file(&source)
            .unwrap_or_else(|error| panic!("parse {}: {error}", path.display()));
        let mut visitor = RustTargetLiterals {
            in_rust_target: false,
            targets: Vec::new(),
        };
        syn::visit::Visit::visit_file(&mut visitor, &syntax);
        assert!(
            !visitor.targets.is_empty(),
            "{} no longer declares rust_target triples",
            path.display()
        );
        visitor.targets
    }

    struct RustTargetLiterals {
        in_rust_target: bool,
        targets: Vec<String>,
    }

    impl<'ast> syn::visit::Visit<'ast> for RustTargetLiterals {
        fn visit_impl_item_fn(&mut self, function: &'ast syn::ImplItemFn) {
            if function.sig.ident != "rust_target" {
                return;
            }
            self.in_rust_target = true;
            syn::visit::visit_impl_item_fn(self, function);
            self.in_rust_target = false;
        }

        fn visit_lit_str(&mut self, literal: &'ast syn::LitStr) {
            if self.in_rust_target {
                self.targets.push(literal.value());
            }
        }
    }

    #[test]
    fn command_rejects_arguments_before_probing() {
        assert_eq!(
            check(vec!["unexpected".to_string()]),
            Err("usage: just toolchain-check".to_string())
        );
    }
}
