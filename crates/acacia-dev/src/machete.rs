use std::path::Path;

#[cfg(test)]
use crate::cargo_subcommand_unavailable_message;
use crate::{
    cargo_subcommand_command, exit_status_label, require_cargo_subcommand, workspace_root,
};

const CARGO_SUBCOMMAND: &str = "machete";
const INSTALL_HINT: &str = "cargo install --locked cargo-machete@0.9.2";

pub(crate) fn machete(args: Vec<String>) -> Result<(), String> {
    if !args.is_empty() {
        return Err("usage: just machete".to_string());
    }

    require_cargo_subcommand(CARGO_SUBCOMMAND, INSTALL_HINT)?;
    let root = workspace_root()?;
    run_machete(&root)
}

fn run_machete(root: &Path) -> Result<(), String> {
    let status = cargo_subcommand_command(CARGO_SUBCOMMAND)
        .current_dir(root)
        .status()
        .map_err(|err| format!("failed to start cargo: {err}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "cargo-machete unused-dependency gate: cargo machete failed with {}",
            exit_status_label(status)
        ))
    }
}

#[cfg(test)]
fn unavailable_message() -> String {
    cargo_subcommand_unavailable_message(CARGO_SUBCOMMAND, INSTALL_HINT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unavailable_message_pins_the_install_command() {
        let message = unavailable_message();
        assert_eq!(
            message,
            "cargo machete is required; install it with \
             `cargo install --locked cargo-machete@0.9.2`"
        );
        assert!(message.contains(INSTALL_HINT));
    }

    #[test]
    fn command_rejects_arguments_before_probing() {
        assert_eq!(
            machete(vec!["unexpected".to_string()]),
            Err("usage: just machete".to_string())
        );
    }
}
