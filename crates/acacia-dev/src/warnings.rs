use std::path::Path;

use crate::{run_status, workspace_root};

/// Crates whose warnings are still ratcheting: they carry known,
/// user-deferred lints under their default (authoring-off) feature set.
const DIRTY_CRATES: &[&str] = &["acacia-render", "acacia-vfx"];

/// Feature flags that silence the deferred warnings in the dirty crates.
/// With these on, the two `display_name` unused-variable lints in
/// `node_descriptors.rs` do not fire, so run B can still deny everything else.
const DIRTY_CRATE_FEATURES: &[&str] = &["authoring"];

pub(crate) fn warnings(args: Vec<String>) -> Result<(), String> {
    if !args.is_empty() {
        return Err("usage: just warnings".to_string());
    }
    let root = workspace_root()?;

    println!();
    println!("==> Run A: clippy --workspace, denying every warning outside the ratchet");
    run_clippy(
        &root,
        "run A (clean-crate workspace)",
        &clean_workspace_args(),
    )?;

    println!();
    println!("==> Run B: clippy on the ratchet crates with authoring features on");
    run_clippy(
        &root,
        "run B (ratchet crates, authoring on)",
        &dirty_crate_args(),
    )?;

    println!();
    println!("clippy warnings ratchet: no warnings across the clean-crate set");
    Ok(())
}

/// Run A: deny all warnings across the whole workspace except the crates that
/// still carry deferred lints. Builds the `--exclude` flags from `DIRTY_CRATES`.
fn clean_workspace_args() -> Vec<String> {
    let mut args = vec!["clippy".to_string(), "--workspace".to_string()];
    for crate_name in DIRTY_CRATES {
        args.push("--exclude".to_string());
        args.push((*crate_name).to_string());
    }
    args.push("--all-targets".to_string());
    args.push("--locked".to_string());
    args.push("--".to_string());
    args.push("-D".to_string());
    args.push("warnings".to_string());
    args
}

/// Run B: deny all warnings in the ratchet crates with their carve-out features
/// enabled, so the deferred lints stay quiet while everything else is denied.
/// Builds the `-p` and `--features` flags from the consts.
fn dirty_crate_args() -> Vec<String> {
    let mut args = vec!["clippy".to_string()];
    for crate_name in DIRTY_CRATES {
        args.push("-p".to_string());
        args.push((*crate_name).to_string());
    }
    args.push("--all-targets".to_string());
    args.push("--locked".to_string());
    for feature in DIRTY_CRATE_FEATURES {
        args.push("--features".to_string());
        args.push((*feature).to_string());
    }
    args.push("--".to_string());
    args.push("-D".to_string());
    args.push("warnings".to_string());
    args
}

fn run_clippy(root: &Path, label: &str, args: &[String]) -> Result<(), String> {
    run_status(root, "cargo", args).map_err(|err| format!("clippy warnings ratchet {label}: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contains_pair(args: &[String], first: &str, second: &str) -> bool {
        args.windows(2)
            .any(|pair| pair[0] == first && pair[1] == second)
    }

    #[test]
    fn ratchet_consts_are_non_empty() {
        assert!(!DIRTY_CRATES.is_empty());
        assert!(!DIRTY_CRATE_FEATURES.is_empty());
    }

    #[test]
    fn clean_workspace_run_excludes_every_ratchet_crate() {
        let args = clean_workspace_args();
        assert!(args.contains(&"--workspace".to_string()));
        for crate_name in DIRTY_CRATES {
            assert!(
                contains_pair(&args, "--exclude", crate_name),
                "run A is missing --exclude {crate_name}"
            );
        }
        assert!(!args.contains(&"--features".to_string()));
        assert!(contains_pair(&args, "-D", "warnings"));
    }

    #[test]
    fn dirty_run_targets_ratchet_crates_with_their_features() {
        let args = dirty_crate_args();
        for crate_name in DIRTY_CRATES {
            assert!(
                contains_pair(&args, "-p", crate_name),
                "run B is missing -p {crate_name}"
            );
        }
        for feature in DIRTY_CRATE_FEATURES {
            assert!(
                contains_pair(&args, "--features", feature),
                "run B is missing --features {feature}"
            );
        }
        assert!(!args.contains(&"--exclude".to_string()));
        assert!(contains_pair(&args, "-D", "warnings"));
    }
}
