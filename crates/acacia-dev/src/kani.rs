use std::{path::Path, process::Command, time::Duration};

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
    let version = command(&root, &["kani", "--version"], 120)?;
    if version.trim() != format!("Kani Rust Verifier {VERSION} (cargo plugin)\nCBMC {CBMC_VERSION}")
    {
        return Err(format!(
            "expected cargo-kani {VERSION}, got {version:?}; run just kani setup"
        ));
    }
    command(
        &root,
        &[
            "kani",
            "-p",
            "acacia-ecs",
            "--lib",
            "--no-default-features",
            "--harness",
            "layers::proofs::contact_symmetry",
            "--default-unwind",
            "1",
            "--solver",
            "cadical",
            "--output-format",
            "terse",
            "-Z",
            "unstable-options",
            "--harness-timeout",
            "120s",
        ],
        600,
    )?;
    Ok(())
}

fn command(root: &Path, args: &[&str], seconds: u64) -> Result<String, String> {
    let mut command = Command::new("cargo");
    command
        .current_dir(root)
        .args(args)
        .env_remove("CARGO_PKG_NAME");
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
