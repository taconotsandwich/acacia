use crate::BundleError;

/// Run a bundle command; the player builds take `overrides`, the user
/// overrides the entry point read.
pub fn cmd_bundle(mut args: Vec<String>, overrides: acacia_build::EnvOverrides) -> Result<(), BundleError> {
    while args.first().is_some_and(|arg| arg == "--") {
        args.remove(0);
    }
    let Some(command) = args.first().cloned() else {
        return crate::cmd_build_bundle(args, overrides);
    };
    if command.starts_with('-') && !matches!(command.as_str(), "-h" | "--help") {
        return crate::cmd_build_bundle(args, overrides);
    }
    args.remove(0);
    match command.as_str() {
        "build" => crate::cmd_build_bundle(args, overrides),
        "install" => crate::app_install::install(args, false, overrides).map_err(BundleError::Step),
        "reinstall" => crate::app_install::install(args, true, overrides).map_err(BundleError::Step),
        "uninstall" => crate::app_install::uninstall(args).map_err(BundleError::Step),
        "dev" => crate::dev_install::cmd_dev_bundle(args, overrides).map_err(BundleError::Step),
        "help" | "-h" | "--help" => {
            print_help();
            Ok(())
        }
        other => Err(BundleError::UnknownCommand {
            command: other.to_owned(),
        }),
    }
}

fn print_help() {
    println!("Usage: just bundle [command] [arguments]");
    println!();
    println!("Default: build the full development bundle for this host.");
    println!();
    println!("  build [profile-or-package]  Build and stage a bundle; defaults to full.");
    println!("  install                     Build and install the full release application.");
    println!("  reinstall                   Rebuild and replace the installed application.");
    println!("  uninstall                   Remove the normal application installation.");
    println!("  dev                         Manage separate named development slots.");
    println!();
    println!("Normal installation commands require no arguments.");
    println!("Use just bundle <command> --help for options.");
}
