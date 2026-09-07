use std::path::Path;

#[cfg(test)]
use crate::cargo_subcommand_unavailable_message;
use crate::{
    cargo_subcommand_command, exit_status_label, require_cargo_subcommand, workspace_root,
};

const CARGO_SUBCOMMAND: &str = "deny";
const INSTALL_HINT: &str = "cargo install --locked cargo-deny@0.20.2";

pub(crate) fn deny(args: Vec<String>) -> Result<(), String> {
    if acacia_dev_bundle::prepare_clap_args(&args, &[]) == ["--help"] {
        println!("Usage: just check deny [cargo-deny check options]");
        println!();
        println!("Check dependency policy. Additional arguments go to cargo deny check.");
        return Ok(());
    }
    require_cargo_subcommand(CARGO_SUBCOMMAND, INSTALL_HINT)?;
    let root = workspace_root()?;
    run_deny(&root, &args)
}

fn run_deny(root: &Path, args: &[String]) -> Result<(), String> {
    let status = cargo_subcommand_command(CARGO_SUBCOMMAND)
        .current_dir(root)
        .arg("check")
        .args(args)
        .status()
        .map_err(|err| format!("failed to start cargo: {err}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "cargo-deny supply-chain policy: cargo deny check failed with {}",
            exit_status_label(status)
        ))
    }
}

#[cfg(test)]
fn unavailable_message() -> String {
    cargo_subcommand_unavailable_message(CARGO_SUBCOMMAND, INSTALL_HINT)
}

#[cfg(test)]
#[path = "tests/deny/mod.rs"]
mod tests;
