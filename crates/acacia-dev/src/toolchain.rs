use std::{
    ffi::{OsStr, OsString},
    fmt, io,
    path::{Path, PathBuf},
    process::{Command, Output},
};

use serde::Deserialize;

use crate::dev_tools::{INSTALL_HINT, PINS};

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

#[derive(Debug, Deserialize)]
struct NextestConfig {
    #[serde(rename = "nextest-version")]
    nextest_version: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ToolchainPins {
    rust: Version,
    dotnet: Version,
    nextest: String,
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

        let nextest_path = root.join(".config/nextest.toml");
        let nextest_file = read_text(&nextest_path)?;
        let nextest_config: NextestConfig = toml::from_str(&nextest_file)
            .map_err(|error| format!("parse {}: {error}", nextest_path.display()))?;

        Ok(Self {
            rust,
            dotnet,
            nextest: nextest_config.nextest_version,
        })
    }
}

/// Probes every pinned toolchain and tool, then reports every mismatch at once.
pub(crate) fn check(args: Vec<String>) -> Result<(), String> {
    if !args.is_empty() {
        return Err("usage: just check toolchain".to_string());
    }
    let root = super::workspace_root()?;
    let pins = ToolchainPins::load(&root)?;
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| OsString::from("rustc"));
    let mut checks = vec![
        check_rustc(pins.rust, probe(&root, command(rustc, &["--version"]))),
        check_dotnet(pins.dotnet, probe(&root, command("dotnet", &["--version"]))),
    ];
    for (tool, pin) in [
        ("deny", &PINS.cargo_deny),
        ("hack", &PINS.cargo_hack),
        ("llvm-cov", &PINS.cargo_llvm_cov),
        ("machete", &PINS.cargo_machete),
        ("mutants", &PINS.cargo_mutants),
        ("nextest", &pins.nextest),
    ] {
        checks.push(check_tool(
            &format!("cargo-{tool}"),
            pin,
            probe(&root, cargo_version(tool)),
        ));
    }
    checks.push(check_tool(
        "just",
        &PINS.just,
        probe(&root, command("just", &["--version"])),
    ));
    checks.push(check_kani(
        &PINS.kani_verifier,
        crate::kani::require_setup(&root, &PINS.kani_verifier)
            .and_then(|()| probe(&root, cargo_version("kani"))),
    ));
    let miri = PINS.miri_toolchain.as_str();
    checks.push(check_miri(
        miri,
        probe(
            &root,
            command(
                "rustup",
                &["component", "list", "--installed", "--toolchain", miri],
            ),
        ),
    ));
    checks.push(check_node(probe(&root, command("node", &["--version"]))));
    checks.push(check_chrome_for_testing(
        acacia_chrome_for_testing::chrome_for_testing(),
    ));
    println!("{}", report(checks)?);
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

fn command(program: impl AsRef<OsStr>, args: &[&str]) -> Command {
    let mut command = Command::new(program);
    command.args(args);
    command
}

fn cargo_version(tool: &str) -> Command {
    let mut command = crate::cargo_subcommand_command(tool);
    command.arg("--version");
    command
}

/// Runs a version probe from the workspace root and returns its stdout. rustup
/// installs a missing toolchain to answer a probe unless auto-install is off,
/// and the check must never install.
fn probe(root: &Path, mut command: Command) -> Result<String, String> {
    let label = std::iter::once(command.get_program())
        .chain(command.get_args())
        .map(|part| part.to_string_lossy())
        .collect::<Vec<_>>()
        .join(" ");
    command.current_dir(root).env("RUSTUP_AUTO_INSTALL", "0");
    captured_stdout(
        &label,
        crate::process::run_captured_command(&mut command, crate::process::VERIFIER_HELPER_TIMEOUT),
    )
}

/// The stdout of a finished probe, or why there is none.
fn captured_stdout(command: &str, output: io::Result<Output>) -> Result<String, String> {
    let output = output.map_err(|error| format!("could not run `{command}`: {error}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let reason = stderr
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .unwrap_or("no output");
        return Err(format!(
            "`{command}` failed with {}: {reason}",
            crate::exit_status_label(output.status)
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

// Each check below turns one probe into a summary when the pin holds, or into
// the failure line `report` lists.

fn check_rustc(pin: Version, output: Result<String, String>) -> Result<String, String> {
    match output.and_then(|output| parse_rustc_output(&output)) {
        Ok(active) if active == pin => Ok(format!("rustc {active}")),
        Ok(active) => Err(format!("rustc {pin} (rust-toolchain.toml): found {active}")),
        Err(error) => Err(format!("rustc {pin} (rust-toolchain.toml): {error}")),
    }
}

fn check_dotnet(pin: Version, output: Result<String, String>) -> Result<String, String> {
    match output.and_then(|output| Version::parse(output.trim(), "active dotnet SDK version")) {
        Ok(active) if active == pin => Ok(format!("dotnet SDK {active}")),
        Ok(active) => Err(format!("dotnet SDK {pin} (global.json): found {active}")),
        Err(error) => Err(format!("dotnet SDK {pin} (global.json): {error}")),
    }
}

/// The first line of a tool's `--version` must hold the pin as a whole word:
/// cargo-machete prints only the version, and cargo-nextest appends its commit.
fn check_tool(tool: &str, pin: &str, output: Result<String, String>) -> Result<String, String> {
    let output = output.map_err(|error| format!("{tool} {pin}: {error}"))?;
    let first = output.lines().next().unwrap_or_default().trim();
    if first.split_whitespace().any(|word| word == pin) {
        Ok(format!("{tool} {pin}"))
    } else {
        Err(format!("{tool} {pin}: found {first:?}"))
    }
}

fn check_kani(pin: &str, output: Result<String, String>) -> Result<String, String> {
    let output = output.map_err(|error| format!("cargo-kani {pin}: {error}"))?;
    crate::kani::validate_version(&output, pin)?;
    Ok(format!("cargo-kani {pin}"))
}

/// The pinned nightly needs `rust-src` and miri, which rustup lists as
/// `miri-<host>`.
fn check_miri(toolchain: &str, output: Result<String, String>) -> Result<String, String> {
    let output = output.map_err(|error| format!("miri toolchain {toolchain}: {error}"))?;
    let components = output.lines().map(str::trim).collect::<Vec<_>>();
    let mut missing = Vec::new();
    if !components
        .iter()
        .any(|component| *component == "miri" || component.starts_with("miri-"))
    {
        missing.push("miri");
    }
    if !components.contains(&"rust-src") {
        missing.push("rust-src");
    }
    if missing.is_empty() {
        Ok(format!("miri toolchain {toolchain}"))
    } else {
        Err(format!(
            "miri toolchain {toolchain}: missing {}",
            missing.join(", ")
        ))
    }
}

/// node is not pinned; it only has to run.
fn check_node(output: Result<String, String>) -> Result<String, String> {
    output
        .map(|version| format!("node {}", version.trim()))
        .map_err(|error| format!("node: {error}"))
}

/// The browser tests' Chrome for Testing: `ACACIA_CHROME_FOR_TESTING_PATH`
/// must name the pinned build. The failure names the variable and the version.
fn check_chrome_for_testing(
    located: Result<PathBuf, acacia_chrome_for_testing::Missing>,
) -> Result<String, String> {
    let version = acacia_chrome_for_testing::version();
    located
        .map(|_| format!("Chrome for Testing {version}"))
        .map_err(|missing| missing.to_string())
}

/// Names every satisfied pin, or lists every failure followed by the install hint
/// once.
fn report(checks: Vec<Result<String, String>>) -> Result<String, String> {
    let mut satisfied = Vec::new();
    let mut failures = Vec::new();
    for check in checks {
        match check {
            Ok(summary) => satisfied.push(summary),
            Err(failure) => failures.push(failure),
        }
    }
    if failures.is_empty() {
        return Ok(format!(
            "active toolchains and tools satisfy pins: {}",
            satisfied.join(", ")
        ));
    }
    Err(format!(
        "{} toolchain pin check(s) failed:\n  {}\n{INSTALL_HINT}",
        failures.len(),
        failures.join("\n  ")
    ))
}

#[cfg(test)]
#[path = "tests/toolchain/mod.rs"]
mod tests;
