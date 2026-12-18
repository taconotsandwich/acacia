use std::path::PathBuf;

use acacia_dev_support::{DEFAULT_ENGINE_PROFILE, parse_clap, prepare_clap_args};
use clap::Parser;

use crate::{
    BundleError, InstallError,
    target_platform::{BundleTargetPlatform, TargetPlatform},
};

use super::{bundle_id::BundleId, parse_prefix};

const INSTALL_VALUE_OPTIONS: &[&str] = &["--prefix", "--target-platform"];
const MANAGEMENT_VALUE_OPTIONS: &[&str] = &["--prefix"];

#[derive(Debug, Parser)]
#[command(
    disable_help_flag = true,
    disable_version_flag = true,
    args_override_self = true,
    color = clap::ColorChoice::Never
)]
struct BundleInstallArgs {
    #[arg(long, value_parser = parse_prefix)]
    prefix: Option<PathBuf>,
    #[arg(long, value_parser = TargetPlatform::parse)]
    target_platform: Option<TargetPlatform>,
    #[arg(long)]
    clean: bool,
    #[arg(long)]
    release: bool,
    #[arg(long)]
    help: bool,
    #[arg(value_name = "ARGUMENT")]
    positional: Vec<String>,
}

#[derive(Debug, Parser)]
#[command(
    disable_help_flag = true,
    disable_version_flag = true,
    args_override_self = true,
    color = clap::ColorChoice::Never
)]
struct ManagementArgs {
    #[arg(long, value_parser = parse_prefix)]
    prefix: Option<PathBuf>,
    #[arg(long)]
    help: bool,
    #[arg(value_name = "ID")]
    positional: Vec<String>,
}

#[derive(Debug, Eq, PartialEq)]
pub(super) struct BundleInstallOptions {
    pub(super) id: BundleId,
    pub(super) prefix: Option<PathBuf>,
    pub(super) target_platform: Option<TargetPlatform>,
    pub(super) build_args: Vec<String>,
    pub(super) help: bool,
}

#[derive(Debug, Eq, PartialEq)]
pub(super) struct BundleUseOptions {
    pub(super) id: BundleId,
    pub(super) prefix: Option<PathBuf>,
    pub(super) help: bool,
}

impl BundleUseOptions {
    pub(super) fn parse(args: Vec<String>) -> Result<Self, BundleError> {
        let parsed = parse_management_args(args, "use")?;
        if parsed.help {
            return Ok(Self {
                id: parsed
                    .positional
                    .first()
                    .map(|value| BundleId::parse(value))
                    .transpose()?
                    .unwrap_or(BundleId::parse("help")?),
                prefix: parsed.prefix,
                help: parsed.help,
            });
        }
        if parsed.positional.len() != 1 {
            return Err(InstallError::MissingDevCommandId {
                command: "use",
                exact: true,
            }
            .into());
        }
        Ok(Self {
            id: BundleId::parse(&parsed.positional[0])?,
            prefix: parsed.prefix,
            help: parsed.help,
        })
    }
}

#[derive(Debug, Eq, PartialEq)]
pub(super) struct BundleListOptions {
    pub(super) prefix: Option<PathBuf>,
    pub(super) help: bool,
}

#[derive(Debug, Eq, PartialEq)]
pub(super) struct BundleUninstallOptions {
    pub(super) id: BundleId,
    pub(super) prefix: Option<PathBuf>,
    pub(super) help: bool,
}

impl BundleUninstallOptions {
    pub(super) fn parse(args: Vec<String>) -> Result<Self, BundleError> {
        let parsed = parse_management_args(args, "uninstall")?;
        if parsed.help {
            return Ok(Self {
                id: parsed
                    .positional
                    .first()
                    .map(|value| BundleId::parse(value))
                    .transpose()?
                    .unwrap_or(BundleId::parse("help")?),
                prefix: parsed.prefix,
                help: parsed.help,
            });
        }
        if parsed.positional.len() != 1 {
            return Err(InstallError::MissingDevCommandId {
                command: "uninstall",
                exact: true,
            }
            .into());
        }
        Ok(Self {
            id: BundleId::parse(&parsed.positional[0])?,
            prefix: parsed.prefix,
            help: parsed.help,
        })
    }
}

impl BundleListOptions {
    pub(super) fn parse(args: Vec<String>) -> Result<Self, BundleError> {
        let parsed = parse_management_args(args, "list")?;
        if !parsed.positional.is_empty() {
            return Err(InstallError::UnexpectedDevArgument {
                command: "list",
                argument: parsed.positional[0].clone(),
            }
            .into());
        }
        Ok(Self {
            prefix: parsed.prefix,
            help: parsed.help,
        })
    }
}

impl BundleInstallOptions {
    pub(super) fn parse(args: Vec<String>) -> Result<Self, BundleError> {
        let clap_args = prepare_clap_args(&args, INSTALL_VALUE_OPTIONS);
        let parsed = parse_clap::<BundleInstallArgs>("bundle dev install", &clap_args)?;
        let mut positional = parsed.positional.into_iter();
        let id = positional.next().map(|value| BundleId::parse(&value)).transpose()?;
        let selector = positional.next();
        if let Some(unexpected) = positional.next() {
            return Err(InstallError::UnexpectedDevArgument {
                command: "install",
                argument: unexpected,
            }
            .into());
        }
        if parsed.help {
            return Ok(Self {
                id: id.unwrap_or(BundleId::parse("help")?),
                prefix: parsed.prefix,
                target_platform: parsed.target_platform,
                build_args: Vec::new(),
                help: parsed.help,
            });
        }
        let id = id.ok_or(InstallError::MissingDevCommandId {
            command: "install",
            exact: false,
        })?;
        let build_flags = forwarded_build_args(&args);
        let build_args = selector.into_iter().chain(build_flags).collect();
        Ok(Self {
            id,
            prefix: parsed.prefix,
            target_platform: parsed.target_platform,
            build_args,
            help: parsed.help,
        })
    }

    pub(super) fn validate_host_target(&self, host: TargetPlatform) -> Result<(), InstallError> {
        if let Some(target) = self.target_platform
            && target != host
        {
            return Err(InstallError::InstallTargetHostMismatch {
                target: target.id(),
                host: host.id(),
            });
        }
        Ok(())
    }
}

pub(super) fn print_bundle_install_help() {
    println!("Usage: just bundle dev install <id> [profile-or-package] [options]");
    println!();
    println!("Build and install a named Acacia development bundle for the host platform.");
    println!("The profile defaults to {DEFAULT_ENGINE_PROFILE}; only the installation id is required.");
    println!("Installing an inactive id does not activate it; reinstalling an id upgrades that slot.");
    println!();
    println!("Options:");
    println!("  --prefix <absolute-path>      Install under a custom prefix.");
    println!("  --target-platform <platform>  Must match the detected host platform.");
    println!("  --clean                       Clean selected build artifacts first.");
    println!("  --release                     Build and install release artifacts.");
    println!("  -h, --help                    Show this help.");
}

pub(super) fn print_bundle_use_help() {
    println!("Usage: just bundle dev use <id> [--prefix <absolute-path>]");
    println!();
    println!("Atomically point Acacia development commands at an installed bundle.");
}

pub(super) fn print_bundle_list_help() {
    println!("Usage: just bundle dev list [--prefix <absolute-path>]");
    println!();
    println!("List installed bundles in deterministic id order; * marks the active bundle.");
    println!("A bundle whose selector this checkout no longer builds is marked outdated.");
}

pub(super) fn print_bundle_uninstall_help() {
    println!("Usage: just bundle dev uninstall <id> [--prefix <absolute-path>]");
    println!();
    println!("Remove one owned bundle slot. Removing the active slot also clears its command links.");
}

fn parse_management_args(args: Vec<String>, command: &str) -> Result<ManagementArgs, BundleError> {
    let clap_args = prepare_clap_args(&args, MANAGEMENT_VALUE_OPTIONS);
    Ok(parse_clap(&format!("bundle dev {command}"), &clap_args)?)
}

fn forwarded_build_args(args: &[String]) -> Vec<String> {
    let mut forwarded = Vec::new();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--prefix" => {
                args.next();
            }
            "--target-platform" => {
                forwarded.push(arg.clone());
                if let Some(value) = args.next() {
                    forwarded.push(value.clone());
                }
            }
            "--clean" | "--release" => forwarded.push(arg.clone()),
            value if value.starts_with("--target-platform=") => {
                forwarded.push(arg.clone());
            }
            _ => {}
        }
    }
    forwarded
}

#[cfg(test)]
#[path = "../tests/dev_install/named_options/mod.rs"]
mod tests;
