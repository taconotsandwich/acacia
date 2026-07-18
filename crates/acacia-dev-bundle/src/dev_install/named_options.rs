use std::path::PathBuf;

use super::{bundle_id::BundleId, parse_prefix, InstallPlatform};

#[derive(Debug, Eq, PartialEq)]
pub(super) struct BundleInstallOptions {
    pub(super) id: BundleId,
    pub(super) prefix: Option<PathBuf>,
    pub(super) target_platform: Option<InstallPlatform>,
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
        let (positional, prefix, help) = parse_management_args(args, "use")?;
        if help {
            return Ok(Self {
                id: positional
                    .first()
                    .map(|value| BundleId::parse(value))
                    .transpose()?
                    .unwrap_or(BundleId::parse("help")?),
                prefix,
                help,
            });
        }
        if positional.len() != 1 {
            return Err("bundle use requires exactly one id".to_string());
        }
        Ok(Self {
            id: BundleId::parse(&positional[0])?,
            prefix,
            help,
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
        let (positional, prefix, help) = parse_management_args(args, "uninstall")?;
        if help {
            return Ok(Self {
                id: positional
                    .first()
                    .map(|value| BundleId::parse(value))
                    .transpose()?
                    .unwrap_or(BundleId::parse("help")?),
                prefix,
                help,
            });
        }
        if positional.len() != 1 {
            return Err("bundle uninstall requires exactly one id".to_string());
        }
        Ok(Self {
            id: BundleId::parse(&positional[0])?,
            prefix,
            help,
        })
    }
}

impl BundleListOptions {
    pub(super) fn parse(args: Vec<String>) -> Result<Self, String> {
        let (positional, prefix, help) = parse_management_args(args, "list")?;
        if !positional.is_empty() {
            return Err(format!(
                "bundle list accepts no positional arguments; unexpected '{}'",
                positional[0]
            ));
        }
        Ok(Self { prefix, help })
    }
}

impl BundleInstallOptions {
    pub(super) fn parse(args: Vec<String>) -> Result<Self, String> {
        let mut id = None;
        let mut selector = None;
        let mut prefix = None;
        let mut target_platform = None;
        let mut build_flags = Vec::new();
        let mut help = false;
        let mut index = 0;
        while index < args.len() {
            let arg = &args[index];
            match arg.as_str() {
                "-h" | "--help" => help = true,
                "--" => {}
                "--prefix" => {
                    index += 1;
                    let value = args
                        .get(index)
                        .ok_or_else(|| "--prefix requires a value".to_string())?;
                    prefix = Some(parse_prefix(value)?);
                }
                value if value.starts_with("--prefix=") => {
                    prefix = Some(parse_prefix(&value["--prefix=".len()..])?);
                }
                "--target-platform" => {
                    index += 1;
                    let value = args
                        .get(index)
                        .ok_or_else(|| "--target-platform requires a value".to_string())?;
                    target_platform = Some(InstallPlatform::parse(value)?);
                    build_flags.push("--target-platform".to_string());
                    build_flags.push(value.clone());
                }
                value if value.starts_with("--target-platform=") => {
                    target_platform = Some(InstallPlatform::parse(
                        &value["--target-platform=".len()..],
                    )?);
                    build_flags.push(value.to_string());
                }
                "--clean" | "--release" => build_flags.push(arg.clone()),
                value if value.starts_with('-') => {
                    return Err(format!("unknown bundle install option '{value}'"));
                }
                value if id.is_none() => id = Some(BundleId::parse(value)?),
                value if selector.is_none() => selector = Some(value.to_string()),
                value => return Err(format!("unexpected bundle install argument '{value}'")),
            }
            index += 1;
        }
        if help {
            return Ok(Self {
                id: id.unwrap_or(BundleId::parse("help")?),
                prefix,
                target_platform,
                build_args: Vec::new(),
                help,
            });
        }
        let id = id.ok_or_else(|| "bundle install requires an id".to_string())?;
        let selector =
            selector.ok_or_else(|| "bundle install requires a build selector".to_string())?;
        let mut build_args = Vec::with_capacity(build_flags.len() + 1);
        build_args.push(selector);
        build_args.extend(build_flags);
        Ok(Self {
            id,
            prefix,
            target_platform,
            build_args,
            help,
        })
    }

    pub(super) fn validate_host_target(&self, host: InstallPlatform) -> Result<(), String> {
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

fn parse_management_args(
    args: Vec<String>,
    command: &str,
) -> Result<(Vec<String>, Option<PathBuf>, bool), String> {
    let mut positional = Vec::new();
    let mut prefix = None;
    let mut help = false;
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        match arg.as_str() {
            "--" => {}
            "-h" | "--help" => help = true,
            "--prefix" => {
                index += 1;
                let value = args
                    .get(index)
                    .ok_or_else(|| "--prefix requires a value".to_string())?;
                prefix = Some(parse_prefix(value)?);
            }
            value if value.starts_with("--prefix=") => {
                prefix = Some(parse_prefix(&value["--prefix=".len()..])?);
            }
            value if value.starts_with('-') => {
                return Err(format!("unknown bundle {command} option '{value}'"));
            }
            value => positional.push(value.to_string()),
        }
        index += 1;
    }
    Ok((positional, prefix, help))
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
        assert_eq!(options.target_platform, Some(InstallPlatform::Ubuntu));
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
