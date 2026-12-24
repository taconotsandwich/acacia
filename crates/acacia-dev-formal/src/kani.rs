use std::{fs, path::Path, time::Duration};

use acacia_dev_support::{
    dev_tools::{INSTALL_HINT, PINS},
    kani_setup::{cargo, require_setup, validate_version},
};

mod export;
mod registry;
mod report;
mod source;
pub(crate) use registry::contract;
use source::whole_tree_source_identity;

pub(crate) const ARTIFACT: &str = "target/verification/kani/classification.json";
pub(crate) const RUSTC_VERSION: &str = "rustc 1.100.0-nightly (8925ea358 2026-08-20)";

const REPORT_SCHEMA: u32 = 0;
const HARNESS_TIMEOUT_SECONDS: u64 = 1800;

pub(crate) fn run(args: Vec<String>) -> Result<(), String> {
    let root = acacia_dev_support::workspace_root().map_err(|error| error.to_string())?;
    if !args.is_empty() {
        return Err("usage: just prove kani".to_owned());
    }
    let directory = root.join("target/verification/kani");
    fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let artifact = root.join(ARTIFACT);
    if artifact.exists() {
        fs::remove_file(&artifact).map_err(|error| error.to_string())?;
    }
    require_setup(&root, &PINS.kani_verifier)
        .map_err(|error| error.to_string())
        .and_then(|()| command(&root, &["kani", "--version"], 120))
        .and_then(|version| validate_version(&version, &PINS.kani_verifier).map_err(|error| error.to_string()))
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
        command(&root, &args, 600 + HARNESS_TIMEOUT_SECONDS * group.proofs.len() as u64)?;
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
            schema: REPORT_SCHEMA,
            source,
            contract: contract(),
            groups,
        },
    )?;
    println!("Classification proof evidence: {ARTIFACT}");
    Ok(())
}

/// Runs cargo with its output passed on as it is written, so the step runner
/// sees cargo build a group's harnesses and keeps that time out of the step's
/// timeout, which then bounds the proofs alone.
fn command(root: &Path, args: &[&str], seconds: u64) -> Result<String, String> {
    let output =
        acacia_dev_support::process::run_relayed_command(&mut cargo(root, args), Some(Duration::from_secs(seconds)))
            .map_err(|error| format!("cargo {}: {error}", args.join(" ")))?;
    if !output.status.success() {
        return Err(format!("cargo {} failed: {}", args.join(" "), output.status));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(test)]
#[path = "tests/kani/mod.rs"]
mod tests;
