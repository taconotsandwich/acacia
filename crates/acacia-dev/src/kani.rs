use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

use crate::dev_tools::{INSTALL_HINT, PINS};

mod export;
mod registry;
mod report;
mod source;
pub(crate) use registry::contract;
use source::whole_tree_source_identity;

pub(crate) const ARTIFACT: &str = "target/verification/kani/classification.json";
pub(crate) const RUSTC_VERSION: &str = "rustc 1.100.0-nightly (8925ea358 2026-08-20)";

pub(crate) const CBMC_VERSION: &str = "6.11.0";

const HARNESS_TIMEOUT_SECONDS: u64 = 1800;

pub(crate) fn run(args: Vec<String>) -> Result<(), String> {
    let root = crate::workspace_root()?;
    if !args.is_empty() {
        return Err("usage: just kani".to_owned());
    }
    let directory = root.join("target/verification/kani");
    fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let artifact = root.join(ARTIFACT);
    if artifact.exists() {
        fs::remove_file(&artifact).map_err(|error| error.to_string())?;
    }
    require_setup(&root, &PINS.kani_verifier)
        .and_then(|()| command(&root, &["kani", "--version"], 120))
        .and_then(|version| validate_version(&version, &PINS.kani_verifier))
        .map_err(|error| format!("{error}; {INSTALL_HINT}"))?;
    let source = whole_tree_source_identity(&root)?;
    let harness_timeout = format!("{HARNESS_TIMEOUT_SECONDS}s");
    let mut groups = Vec::new();
    for group in registry::GROUPS {
        let path = directory.join(format!("{}.json", group.package));
        if path.exists() {
            fs::remove_file(&path).map_err(|error| error.to_string())?;
        }
        let path_string = path.to_str().ok_or("Kani report path is not UTF-8")?;
        let mut args = vec![
            "kani",
            "-p",
            group.package,
            "--lib",
            "--exact",
            "--default-unwind",
            "1",
            "--solver",
            "cadical",
            "--output-format",
            "terse",
            "-j",
            "2",
            "-Z",
            "unstable-options",
            "--harness-timeout",
            &harness_timeout,
            "--export-json",
            path_string,
        ];
        if group.no_default_features {
            args.push("--no-default-features");
        }
        for proof in group.proofs {
            args.extend(["--harness", proof.name]);
        }
        command(
            &root,
            &args,
            600 + HARNESS_TIMEOUT_SECONDS * group.proofs.len() as u64,
        )?;
        let bytes = fs::read(&path).map_err(|error| format!("missing Kani export: {error}"))?;
        let names: Vec<_> = group.proofs.iter().map(|proof| proof.name).collect();
        export::qualify(&bytes, &names)?;
        groups.push(report::GroupReport {
            package: group.package.into(),
            export: serde_json::from_slice(&bytes).map_err(|error| error.to_string())?,
        });
    }
    report::save(
        &root,
        &report::Report {
            schema: 1,
            source,
            contract: contract(),
            groups,
        },
    )?;
    println!("Classification proof evidence: {ARTIFACT}");
    Ok(())
}

/// Checks `cargo kani --version` output against the pinned plugin and the CBMC
/// it ships.
pub(crate) fn validate_version(output: &str, version: &str) -> Result<(), String> {
    if output.trim() == format!("Kani Rust Verifier {version} (cargo plugin)\nCBMC {CBMC_VERSION}")
    {
        Ok(())
    } else {
        Err(format!(
            "expected cargo-kani {version} with CBMC {CBMC_VERSION}, found {:?}",
            output.trim()
        ))
    }
}

/// Succeeds only when `cargo install --list` run from `root` records
/// kani-verifier `version`, and `$KANI_HOME/kani-<version>` (else
/// `~/.kani/kani-<version>`) exists with no `.tar.gz` beside it. The wrapper
/// sets Kani up, downloading its bundle and installing a nightly, on any
/// invocation, `--version` included, that finds its own version's bundle
/// missing or such a `.tar.gz`, so on success the recorded wrapper runs Kani
/// rather than setting it up. A `cargo-kani` that `cargo install` did not
/// record is not checked.
pub(crate) fn require_setup(root: &Path, version: &str) -> Result<(), String> {
    let output = crate::process::run_captured_command(
        &mut cargo(root, &["install", "--list"]),
        crate::process::VERIFIER_HELPER_TIMEOUT,
    )
    .map_err(|error| format!("cargo install --list: {error}"))?;
    if !output.status.success() {
        eprint!("{}", String::from_utf8_lossy(&output.stderr));
        return Err(format!("cargo install --list failed: {}", output.status));
    }
    check_wrapper(&String::from_utf8_lossy(&output.stdout), version)?;
    check_bundle(&bundle_dir(
        root,
        std::env::var("KANI_HOME").ok(),
        std::env::home_dir(),
        version,
    )?)
}

/// Finds kani-verifier `version` in `cargo install --list` output: a
/// `kani-verifier v<version>:` line, with the source before the colon for a git
/// or path install, followed by its indented binaries.
fn check_wrapper(installed: &str, version: &str) -> Result<(), String> {
    let found = installed
        .lines()
        .find_map(|line| line.strip_prefix("kani-verifier v"))
        .and_then(|rest| rest.split([' ', ':']).next());
    match found {
        Some(found) if found == version => Ok(()),
        Some(found) => Err(format!(
            "kani-verifier {found} is installed, {version} is pinned"
        )),
        None => Err("kani-verifier is not installed".to_owned()),
    }
}

/// Where the wrapper keeps its bundle: `$KANI_HOME/kani-<version>`, else
/// `$HOME/.kani/kani-<version>`. A relative `KANI_HOME` names a directory under
/// `root`, where the wrapper runs.
fn bundle_dir(
    root: &Path,
    kani_home: Option<String>,
    home: Option<PathBuf>,
    version: &str,
) -> Result<PathBuf, String> {
    let base = match (kani_home, home) {
        (Some(kani_home), _) => PathBuf::from(kani_home),
        (None, Some(home)) => home.join(".kani"),
        (None, None) => return Err("Kani is not set up: no home directory".to_owned()),
    };
    Ok(root.join(base).join(format!("kani-{version}")))
}

fn check_bundle(bundle: &Path) -> Result<(), String> {
    if !bundle.exists() {
        return Err(format!(
            "Kani is not set up: {} is missing",
            bundle.display()
        ));
    }
    let tarball = bundle
        .parent()
        .and_then(|home| fs::read_dir(home).ok())
        .into_iter()
        .flatten()
        .flatten()
        .find(|entry| {
            entry
                .file_name()
                .to_str()
                .is_some_and(|name| name.ends_with(".tar.gz"))
        });
    match tarball {
        Some(tarball) => Err(format!(
            "Kani is not set up: {} is left over from an interrupted setup",
            tarball.path().display()
        )),
        None => Ok(()),
    }
}

fn command(root: &Path, args: &[&str], seconds: u64) -> Result<String, String> {
    let output =
        crate::process::run_captured_command(&mut cargo(root, args), Duration::from_secs(seconds))
            .map_err(|error| format!("cargo {}: {error}", args.join(" ")))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    print!("{stdout}");
    eprint!("{stderr}");
    if !output.status.success() {
        return Err(format!(
            "cargo {} failed: {}",
            args.join(" "),
            output.status
        ));
    }
    Ok(stdout.into_owned())
}

/// `cargo` from `root` without the caller's compiler overrides. The wrapper
/// points `RUSTUP_TOOLCHAIN` at Kani's nightly, which rustup would install if
/// it were missing unless auto-install is off.
fn cargo(root: &Path, args: &[&str]) -> Command {
    let mut command = Command::new("cargo");
    command
        .current_dir(root)
        .args(args)
        .env("RUSTUP_AUTO_INSTALL", "0");
    for key in [
        "RUSTFLAGS",
        "CARGO_ENCODED_RUSTFLAGS",
        "RUSTC",
        "RUSTC_WRAPPER",
        "RUSTC_WORKSPACE_WRAPPER",
        "KANI_FLAGS",
        "KANIFLAGS",
    ] {
        command.env_remove(key);
    }
    command
}

#[cfg(test)]
#[path = "tests/kani/mod.rs"]
mod tests;
