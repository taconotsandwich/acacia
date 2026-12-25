use std::{
    env,
    ffi::OsString,
    fs,
    io::ErrorKind,
    path::{Component, Path, PathBuf},
};

use acacia_dev_support::DEFAULT_ENGINE_PROFILE;
use acacia_paths::install::Bundle;

use crate::{
    BundleError, InstallError, build_bundle, host_target_platform,
    target_platform::{BundleTargetPlatform as _, TargetPlatform as InstallPlatform},
};

#[path = "dev_install/activation.rs"]
mod activation;
#[path = "dev_install/bundle_id.rs"]
mod bundle_id;
#[path = "dev_install/inventory.rs"]
mod inventory;
#[path = "dev_install/layout.rs"]
mod layout;
#[path = "dev_install/links.rs"]
mod links;
#[path = "dev_install/metadata.rs"]
mod metadata;
#[path = "dev_install/named_options.rs"]
mod named_options;
#[path = "dev_install/ownership.rs"]
mod ownership;
#[path = "dev_install/slot_install.rs"]
mod slot_install;
#[path = "dev_install/slot_uninstall.rs"]
mod slot_uninstall;

use layout::BundleLayout;
pub(crate) use links::{LinkState, create_symlink, read_link_state};
use metadata::BundleShape;
pub(crate) use ownership::{path_entry_exists, remove_dir_if_empty, sibling_transaction_path, transaction_token};

pub(crate) fn validate_outside_dev_slots(path: &Path) -> Result<(), InstallError> {
    for ancestor in path.ancestors() {
        if ancestor
            .file_name()
            .is_some_and(|name| name == layout::BUNDLES_DIRECTORY)
            || (ancestor.is_dir() && holds_owner_marker(ancestor)?)
        {
            return Err(InstallError::PathInsideDevSlot {
                path: path.to_path_buf(),
            });
        }
    }
    Ok(())
}
use named_options::{BundleInstallOptions, BundleListOptions, BundleUninstallOptions, BundleUseOptions};

fn holds_owner_marker(payload: &Path) -> Result<bool, InstallError> {
    for shape in [metadata::BundleShape::Tree, metadata::BundleShape::App] {
        if path_entry_exists(&shape.owner_marker(payload))? {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(crate) fn cmd_dev_bundle(mut args: Vec<String>, overrides: acacia_build::EnvOverrides) -> Result<(), BundleError> {
    while args.first().is_some_and(|arg| arg == "--") {
        args.remove(0);
    }
    let Some(command) = args.first().cloned() else {
        print_bundle_help();
        return Ok(());
    };
    args.remove(0);
    match command.as_str() {
        "install" => cmd_bundle_install(args, overrides),
        "list" => cmd_bundle_list(args),
        "uninstall" => cmd_bundle_uninstall(args),
        "use" => cmd_bundle_use(args),
        "help" | "-h" | "--help" => {
            print_bundle_help();
            Ok(())
        }
        other => Err(InstallError::UnknownDevCommand {
            command: other.to_owned(),
        }
        .into()),
    }
}

fn cmd_bundle_install(args: Vec<String>, overrides: acacia_build::EnvOverrides) -> Result<(), BundleError> {
    let options = BundleInstallOptions::parse(args)?;
    if options.help {
        named_options::print_bundle_install_help();
        return Ok(());
    }
    let host = InstallPlatform::parse(host_target_platform()?)?;
    options.validate_host_target(host)?;
    let initial_layout = current_layout(options.prefix.as_deref())?;
    initial_layout.validate_paths()?;
    let output = build_bundle(options.build_args, overrides)?;
    let layout = current_layout(options.prefix.as_deref())?;
    if layout.prefix != initial_layout.prefix {
        return Err(InstallError::PrefixChanged {
            during: "build",
            before: initial_layout.prefix,
            after: layout.prefix,
        }
        .into());
    }
    let slot = layout.slot(&options.id);
    let installed = slot_install::install_bundle_slot(
        &output.bundle_path,
        &output.canonical_selector,
        host,
        &layout,
        &slot,
        |staged, shape| {
            let root = acacia_dev_support::workspace_root()?;
            match shape {
                BundleShape::App => {
                    crate::dev_bundle::finish_bundle_copy(&root, &Bundle::macos(staged.join("Contents")))?;
                    crate::dev_bundle::seal_dev_app(&acacia_paths::engine_output_root(&root)?, staged)
                }
                BundleShape::Tree => {
                    crate::dev_bundle::finish_bundle_copy(&root, &Bundle::prefix(staged.to_path_buf()))?;
                    Ok(())
                }
            }
        },
    )?;
    println!("installed bundle '{}' at {}", options.id, installed.display());
    Ok(())
}

fn cmd_bundle_use(args: Vec<String>) -> Result<(), BundleError> {
    let options = BundleUseOptions::parse(args)?;
    if options.help {
        named_options::print_bundle_use_help();
        return Ok(());
    }
    let layout = current_layout(options.prefix.as_deref())?;
    let host = InstallPlatform::parse(host_target_platform()?)?;
    let changed = activation::activate_bundle(&layout, &options.id, host)?;
    if changed {
        println!("activated bundle '{}'", options.id);
    } else {
        println!("bundle '{}' is already active", options.id);
    }
    Ok(())
}

fn cmd_bundle_list(args: Vec<String>) -> Result<(), BundleError> {
    let options = BundleListOptions::parse(args)?;
    if options.help {
        named_options::print_bundle_list_help();
        return Ok(());
    }
    let layout = current_layout(options.prefix.as_deref())?;
    let root = acacia_dev_support::workspace_root()?;
    for entry in inventory::bundle_inventory(&layout, &root)? {
        println!(
            "{} {} {} {}{}",
            if entry.active { "*" } else { " " },
            entry.id,
            entry.selector.escape_debug(),
            entry.platform.id(),
            if entry.outdated { " (outdated)" } else { "" }
        );
    }
    Ok(())
}

fn cmd_bundle_uninstall(args: Vec<String>) -> Result<(), BundleError> {
    let options = BundleUninstallOptions::parse(args)?;
    if options.help {
        named_options::print_bundle_uninstall_help();
        return Ok(());
    }
    let layout = current_layout(options.prefix.as_deref())?;
    let was_active = slot_uninstall::uninstall_bundle_slot(&layout, &options.id)?;
    println!(
        "uninstalled bundle '{}'{}",
        options.id,
        if was_active {
            " and cleared its active commands"
        } else {
            ""
        }
    );
    Ok(())
}

fn current_layout(prefix: Option<&Path>) -> Result<BundleLayout, InstallError> {
    let home = env::var_os("HOME").filter(|value| !value.is_empty()).map(PathBuf::from);
    BundleLayout::resolve(prefix, home.as_deref())
}

fn parse_prefix(value: &str) -> Result<PathBuf, InstallError> {
    if value.is_empty() {
        return Err(InstallError::InvalidPrefix {
            reason: "--prefix cannot be empty",
            path: None,
        });
    }
    let path = PathBuf::from(value);
    if !path.is_absolute() {
        return Err(InstallError::InvalidPrefix {
            reason: "--prefix must be an absolute path",
            path: Some(path),
        });
    }
    Ok(path)
}

pub(crate) fn canonicalize_available_path(path: &Path, label: &'static str) -> Result<PathBuf, InstallError> {
    if !path.is_absolute() {
        return Err(InstallError::PathNotAbsolute {
            label,
            path: path.to_path_buf(),
        });
    }
    let mut canonical = PathBuf::new();
    let mut unresolved = Vec::<OsString>::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => canonical.push(prefix.as_os_str()),
            Component::RootDir => canonical.push(Path::new(std::path::MAIN_SEPARATOR_STR)),
            Component::CurDir => {}
            Component::ParentDir => {
                if unresolved.pop().is_none() && !canonical.pop() {
                    return Err(InstallError::PathEscapesRoot {
                        label,
                        path: path.to_path_buf(),
                    });
                }
            }
            Component::Normal(component) => {
                if !unresolved.is_empty() {
                    unresolved.push(component.to_os_string());
                    continue;
                }
                let candidate = canonical.join(component);
                match fs::symlink_metadata(&candidate) {
                    Ok(_) => {
                        canonical = fs::canonicalize(&candidate).map_err(|source| InstallError::IOLabeled {
                            action: "canonicalize",
                            label,
                            path: candidate.clone(),
                            source,
                        })?;
                    }
                    Err(err) if err.kind() == ErrorKind::NotFound => {
                        unresolved.push(component.to_os_string());
                    }
                    Err(source) => {
                        return Err(InstallError::IOLabeled {
                            action: "inspect",
                            label,
                            path: candidate,
                            source,
                        });
                    }
                }
            }
        }
    }
    for component in unresolved {
        canonical.push(component);
    }
    Ok(canonical)
}

pub(crate) fn validate_managed_directory(path: &Path) -> Result<(), InstallError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => Ok(()),
        Ok(_) => Err(InstallError::InvalidPathKind {
            reason: "managed install path must be a regular directory, not a symlink or file",
            path: path.to_path_buf(),
        }),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(()),
        Err(source) => Err(InstallError::IO {
            action: "inspect managed path",
            path: path.to_path_buf(),
            source,
        }),
    }
}

fn validate_metadata_entry(path: &Path) -> Result<(), InstallError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => Ok(()),
        Ok(_) => Err(InstallError::InvalidPathKind {
            reason: "development bundle metadata must be a regular file, not a symlink or directory",
            path: path.to_path_buf(),
        }),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(()),
        Err(source) => Err(InstallError::IO {
            action: "inspect metadata",
            path: path.to_path_buf(),
            source,
        }),
    }
}

pub(crate) fn validate_stable_prefix(prefix: &Path) -> Result<(), InstallError> {
    let resolved = canonicalize_available_path(prefix, "install prefix")?;
    if resolved != prefix {
        return Err(InstallError::PrefixChanged {
            during: "operation",
            before: prefix.to_path_buf(),
            after: resolved,
        });
    }
    Ok(())
}

fn print_bundle_help() {
    println!("Usage: just bundle dev <command> [arguments]");
    println!();
    println!("Manage named development slots and their command links.");
    println!();
    println!("Commands:");
    println!("  install <id> [selector]          Install a named slot; defaults to {DEFAULT_ENGINE_PROFILE}.");
    println!("  use <id>                         Activate one installed slot.");
    println!("  list                             List installed slots.");
    println!("  uninstall <id>                   Remove one installed slot.");
    println!();
    println!("Use just bundle dev <command> --help for options.");
}

#[cfg(test)]
#[path = "tests/dev_install/named_security_tests/mod.rs"]
mod named_security_tests;
