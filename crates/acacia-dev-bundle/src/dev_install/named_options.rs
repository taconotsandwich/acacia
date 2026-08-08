use std::path::PathBuf;

use clap::Parser;

use crate::{
    arguments::{parse_clap, prepare_clap_args},
    target_platform::TargetPlatform,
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
    pub(super) fn parse(args: Vec<String>) -> Result<Self, String> {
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
            return Err("bundle use requires exactly one id".to_string());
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
    pub(super) fn parse(args: Vec<String>) -> Result<Self, String> {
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
            return Err("bundle uninstall requires exactly one id".to_string());
        }
        Ok(Self {
            id: BundleId::parse(&parsed.positional[0])?,
            prefix: parsed.prefix,
            help: parsed.help,
        })
    }
}

impl BundleListOptions {
    pub(super) fn parse(args: Vec<String>) -> Result<Self, String> {
        let parsed = parse_management_args(args, "list")?;
        if !parsed.positional.is_empty() {
            return Err(format!(
                "bundle list accepts no positional arguments; unexpected '{}'",
                parsed.positional[0]
            ));
        }
        Ok(Self {
            prefix: parsed.prefix,
            help: parsed.help,
        })
    }
}

impl BundleInstallOptions {
    pub(super) fn parse(args: Vec<String>) -> Result<Self, String> {
        let clap_args = prepare_clap_args(&args, INSTALL_VALUE_OPTIONS);
        let parsed = parse_clap::<BundleInstallArgs>("bundle install", &clap_args)?;
        let mut positional = parsed.positional.into_iter();
        let id = positional
            .next()
            .map(|value| BundleId::parse(&value))
            .transpose()?;
        let selector = positional.next();
        if let Some(unexpected) = positional.next() {
            return Err(format!("unexpected bundle install argument '{unexpected}'"));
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
        let id = id.ok_or_else(|| "bundle install requires an id".to_string())?;
        let selector =
            selector.ok_or_else(|| "bundle install requires a build selector".to_string())?;
        let build_flags = forwarded_build_args(&args);
        let mut build_args = Vec::with_capacity(build_flags.len() + 1);
        build_args.push(selector);
        build_args.extend(build_flags);
        Ok(Self {
            id,
            prefix: parsed.prefix,
            target_platform: parsed.target_platform,
            build_args,
            help: parsed.help,
        })
    }

    pub(super) fn validate_host_target(&self, host: TargetPlatform) -> Result<(), String> {
        if let Some(target) = self.target_platform {
            if target != host {
                return Err(format!(
                    "install target '{}' does not match host platform '{}'; development installs must target the host",
                    target.id(),
                    host.id()
                ));
            }
        }
        Ok(())
    }
}

pub(super) fn print_bundle_install_help() {
    println!("Usage: just bundle install <id> <profile-or-package> [-- <options>]");
    println!();
    println!("Build and install a named Acacia development bundle for the host platform.");
    println!(
        "Installing an inactive id does not activate it; reinstalling an id upgrades that slot."
    );
    println!();
    println!("Options:");
    println!("  --prefix <absolute-path>      Install under a custom prefix.");
    println!("  --target-platform <platform>  Must match the detected host platform.");
    println!("  --clean                       Clean selected build artifacts first.");
    println!("  --release                     Build and install release artifacts.");
    println!("  -h, --help                    Show this help.");
}

pub(super) fn print_bundle_use_help() {
    println!("Usage: just bundle use <id> [-- --prefix <absolute-path>]");
    println!();
    println!("Atomically point Acacia development commands at an installed bundle.");
}

pub(super) fn print_bundle_list_help() {
    println!("Usage: just bundle list [-- --prefix <absolute-path>]");
    println!();
    println!("List installed bundles in deterministic id order; * marks the active bundle.");
}

pub(super) fn print_bundle_uninstall_help() {
    println!("Usage: just bundle uninstall <id> [-- --prefix <absolute-path>]");
    println!();
    println!(
        "Remove one owned bundle slot. Removing the active slot also clears its command links."
    );
}

fn parse_management_args(args: Vec<String>, command: &str) -> Result<ManagementArgs, String> {
    let clap_args = prepare_clap_args(&args, MANAGEMENT_VALUE_OPTIONS);
    parse_clap(&format!("bundle {command}"), &clap_args)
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
mod tests {
    use super::*;

    #[test]
    fn install_requires_id_and_selector_and_forwards_only_build_options() {
        let options = BundleInstallOptions::parse(vec![
            "nightly".into(),
            "acacia-ui".into(),
            "--prefix=/opt/acacia-dev".into(),
            "--release".into(),
            "--target-platform=ubuntu".into(),
        ])
        .unwrap();

        assert_eq!(options.id.as_str(), "nightly");
        assert_eq!(options.prefix, Some(PathBuf::from("/opt/acacia-dev")));
        assert_eq!(options.target_platform, Some(TargetPlatform::Ubuntu));
        assert_eq!(
            options.build_args,
            ["acacia-ui", "--release", "--target-platform=ubuntu"]
        );
        assert!(BundleInstallOptions::parse(vec!["nightly".into()]).is_err());
        assert!(BundleInstallOptions::parse(vec!["Nightly".into(), "core".into()]).is_err());
    }

    #[test]
    fn use_and_list_have_strict_arity() {
        assert_eq!(
            BundleUseOptions::parse(vec!["nightly".into()])
                .unwrap()
                .id
                .as_str(),
            "nightly"
        );
        assert!(BundleUseOptions::parse(Vec::new()).is_err());
        assert!(BundleUseOptions::parse(vec!["one".into(), "two".into()]).is_err());
        assert!(BundleListOptions::parse(Vec::new()).is_ok());
        assert!(BundleListOptions::parse(vec!["all".into()]).is_err());
        assert_eq!(
            BundleUninstallOptions::parse(vec!["nightly".into()])
                .unwrap()
                .id
                .as_str(),
            "nightly"
        );
        assert!(BundleUninstallOptions::parse(Vec::new()).is_err());
    }
}
