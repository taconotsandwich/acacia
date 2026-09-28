use std::{fs, path::Path, process::Command, time::Duration};

mod export;
mod registry;
mod report;
pub(crate) use registry::contract;
pub(crate) use report::qualify;

pub(crate) const ARTIFACT: &str = "target/verification/kani/classification.json";
pub(crate) const RUSTC_VERSION: &str = "rustc 1.100.0-nightly (8925ea358 2026-08-20)";

pub(crate) const VERSION: &str = "0.68.0";
pub(crate) const CBMC_VERSION: &str = "6.11.0";

pub(crate) fn run(args: Vec<String>) -> Result<(), String> {
    let root = crate::workspace_root()?;
    if args == ["setup"] {
        command(
            &root,
            &["install", "--locked", "kani-verifier", "--version", VERSION],
            1800,
        )?;
        command(&root, &["kani", "setup"], 1800)?;
        return Ok(());
    }
    if !args.is_empty() {
        return Err("usage: just kani [setup]".to_owned());
    }
    let directory = root.join("target/verification/kani");
    fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let artifact = root.join(ARTIFACT);
    if artifact.exists() {
        fs::remove_file(&artifact).map_err(|error| error.to_string())?;
    }
    let version = command(&root, &["kani", "--version"], 120)?;
    if version.trim() != format!("Kani Rust Verifier {VERSION} (cargo plugin)\nCBMC {CBMC_VERSION}")
    {
        return Err(format!(
            "expected cargo-kani {VERSION}, got {version:?}; run just kani setup"
        ));
    }
    let source = crate::verify::whole_tree_source_identity(&root)?;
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
            "600s",
            "--export-json",
            path_string,
        ];
        if group.no_default_features {
            args.push("--no-default-features");
        }
        for proof in group.proofs {
            args.extend(["--harness", proof.name]);
        }
        command(&root, &args, 600 + 600 * group.proofs.len() as u64)?;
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

fn command(root: &Path, args: &[&str], seconds: u64) -> Result<String, String> {
    let mut command = Command::new("cargo");
    command
        .current_dir(root)
        .args(args)
        .env_remove("CARGO_PKG_NAME");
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
    let output =
        crate::verify::run_captured_command(&mut command, None, Duration::from_secs(seconds))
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
