pub fn cmd_bundle(mut args: Vec<String>) -> Result<(), String> {
    while args.first().is_some_and(|arg| arg == "--") {
        args.remove(0);
    }
    let Some(command) = args.first().cloned() else {
        return crate::cmd_build_bundle(args);
    };
    if command.starts_with('-') && !matches!(command.as_str(), "-h" | "--help") {
        return crate::cmd_build_bundle(args);
    }
    args.remove(0);
    match command.as_str() {
        "build" => crate::cmd_build_bundle(args),
        "install" => crate::app_install::install(args, false),
        "reinstall" => crate::app_install::install(args, true),
        "uninstall" => crate::app_install::uninstall(args),
        "dev" => crate::dev_install::cmd_dev_bundle(args),
        "help" | "-h" | "--help" => {
            print_help();
            Ok(())
        }
        other => Err(format!("unknown bundle command '{other}'")),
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
