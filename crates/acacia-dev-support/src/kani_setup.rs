use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

pub const CBMC_VERSION: &str = "6.11.0";

/// Checks `cargo kani --version` output against the pinned plugin and the CBMC
/// it ships.
pub fn validate_version(output: &str, version: &str) -> Result<(), String> {
    if output.trim() == format!("Kani Rust Verifier {version} (cargo plugin)\nCBMC {CBMC_VERSION}") {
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
/// `~/.kani/kani-<version>`) exists with no `.tar.gz` beside it and its
/// `toolchain` still leads to a toolchain. The wrapper
/// sets Kani up, downloading its bundle and installing a nightly, on any
/// invocation, `--version` included, that finds its own version's bundle
/// missing or such a `.tar.gz`, so on success the recorded wrapper runs Kani
/// rather than setting it up. A `cargo-kani` that `cargo install` did not
/// record is not checked.
pub fn require_setup(root: &Path, version: &str) -> Result<(), String> {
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
        Some(found) => Err(format!("kani-verifier {found} is installed, {version} is pinned")),
        None => Err("kani-verifier is not installed".to_owned()),
    }
}

/// Where the wrapper keeps its bundle: `$KANI_HOME/kani-<version>`, else
/// `$HOME/.kani/kani-<version>`. A relative `KANI_HOME` names a directory under
/// `root`, where the wrapper runs.
fn bundle_dir(root: &Path, kani_home: Option<String>, home: Option<PathBuf>, version: &str) -> Result<PathBuf, String> {
    let base = match (kani_home, home) {
        (Some(kani_home), _) => PathBuf::from(kani_home),
        (None, Some(home)) => home.join(".kani"),
        (None, None) => return Err("Kani is not set up: no home directory".to_owned()),
    };
    Ok(root.join(base).join(format!("kani-{version}")))
}

/// The bundle's `toolchain` links to the rustup nightly Kani compiles with.
/// The wrapper does not set Kani up again when that nightly is gone, and every
/// run then fails to start cargo.
fn check_bundle(bundle: &Path) -> Result<(), String> {
    if !bundle.exists() {
        return Err(format!("Kani is not set up: {} is missing", bundle.display()));
    }
    let tarball = bundle
        .parent()
        .and_then(|home| fs::read_dir(home).ok())
        .into_iter()
        .flatten()
        .flatten()
        .find(|entry| entry.file_name().to_str().is_some_and(|name| name.ends_with(".tar.gz")));
    if let Some(tarball) = tarball {
        return Err(format!(
            "Kani is not set up: {} is left over from an interrupted setup",
            tarball.path().display()
        ));
    }
    let toolchain = bundle.join("toolchain");
    if toolchain.exists() {
        Ok(())
    } else {
        Err(format!(
            "Kani is not set up: {} does not lead to Kani's Rust toolchain",
            toolchain.display()
        ))
    }
}

/// `cargo` from `root` without the caller's compiler overrides. The wrapper
/// points `RUSTUP_TOOLCHAIN` at Kani's nightly, which rustup would install if
/// it were missing unless auto-install is off. An empty `RUSTC_WRAPPER`
/// overrides the workspace's sccache, which cannot wrap Kani's compiler.
pub fn cargo(root: &Path, args: &[&str]) -> Command {
    let mut command = Command::new("cargo");
    command
        .current_dir(root)
        .args(args)
        .env("RUSTUP_AUTO_INSTALL", "0")
        .env("RUSTC_WRAPPER", "");
    for key in [
        "RUSTFLAGS",
        "CARGO_ENCODED_RUSTFLAGS",
        "RUSTC",
        "RUSTC_WORKSPACE_WRAPPER",
        "KANI_FLAGS",
        "KANIFLAGS",
    ] {
        command.env_remove(key);
    }
    command
}

#[cfg(test)]
#[path = "tests/kani_setup/mod.rs"]
mod tests;
