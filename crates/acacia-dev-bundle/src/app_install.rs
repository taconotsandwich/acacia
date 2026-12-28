use std::{
    env,
    path::{Path, PathBuf},
};

use acacia_dev_support::{parse_clap, prepare_clap_args};

use crate::{
    BundleError, InstallError, build_bundle,
    dev_bundle::package::{self, MacosPackageOptions},
    host_target_platform,
    target_platform::{BundleTargetPlatform, TargetPlatform},
};

mod layout;
mod transaction;

use layout::Layout;

#[derive(clap::Parser)]
#[command(disable_help_flag = true, disable_version_flag = true, color = clap::ColorChoice::Never)]
struct InstallOptions {
    #[arg(long, value_parser = parse_prefix)]
    prefix: Option<PathBuf>,
    #[arg(long)]
    signing_identity: Option<String>,
    #[arg(long)]
    help: bool,
}

#[derive(clap::Parser)]
#[command(disable_help_flag = true, disable_version_flag = true, color = clap::ColorChoice::Never)]
struct UninstallOptions {
    #[arg(long, value_parser = parse_prefix)]
    prefix: Option<PathBuf>,
    #[arg(long)]
    help: bool,
}

fn parse_prefix(value: &str) -> Result<PathBuf, InstallError> {
    if !Path::new(value).is_absolute() || value.chars().any(char::is_control) {
        return Err(InstallError::InvalidPrefix {
            reason: "--prefix requires an absolute path without control characters",
            path: None,
        });
    }
    Ok(PathBuf::from(value))
}

pub(crate) fn install(
    args: Vec<String>,
    reinstall: bool,
    overrides: acacia_build::EnvOverrides,
) -> Result<(), BundleError> {
    let command = if reinstall { "reinstall" } else { "install" };
    let args = prepare_clap_args(&args, &["--prefix", "--signing-identity"]);
    let options: InstallOptions = parse_clap(&format!("bundle {command}"), &args)?;
    if options.help {
        print_install_help(command);
        return Ok(());
    }
    let platform = TargetPlatform::parse(host_target_platform()?)?;
    if options.signing_identity.is_some() && !platform.is_macos() {
        return Err(InstallError::SigningIdentityRequiresMacos.into());
    }
    let layout = current_layout(options.prefix.as_deref(), platform)?;
    let _lock = layout.lock()?;
    if layout.installed()?.is_none() && reinstall {
        return Err(InstallError::NotInstalled.into());
    }
    let root = acacia_dev_support::workspace_root()?;
    let output_root = acacia_paths::engine_output_root(&root)?;
    let (signing, warning) = platform
        .is_macos()
        .then(|| MacosPackageOptions::for_install(options.signing_identity.as_deref(), &overrides))
        .unzip();
    let warning = warning.flatten();
    if let Some(warning) = &warning {
        eprintln!("warning: {warning}");
    }
    if let Some(signing) = &signing {
        package::check_signing_identity(&output_root, signing)?;
    }
    let output = build_bundle(release_build_args(), overrides.clone())?;
    let command = transaction::install(&output.bundle_path, &layout, |staged| {
        crate::dev_bundle::finish_bundle_copy(&root, &layout.bundle_at(staged))?;
        if let Some(signing) = &signing {
            package::sign_macos_app(&output_root, staged, signing)?;
        }
        Ok(())
    })?;
    refresh_linux_desktop_databases(&layout);
    println!("installed Acacia at {}", layout.payload.display());
    if let Some(command) = command {
        println!("linked {} to its CLI", command.display());
    }
    if let Some(warning) = &warning {
        eprintln!("warning: {warning}");
    }
    Ok(())
}

/// The `bundle build` arguments of the normal application: a release build
/// of the full profile, named so it never takes the development default.
fn release_build_args() -> Vec<String> {
    ["full", "--release"].map(str::to_string).to_vec()
}

pub(crate) fn uninstall(args: Vec<String>) -> Result<(), BundleError> {
    let args = prepare_clap_args(&args, &["--prefix"]);
    let options: UninstallOptions = parse_clap("bundle uninstall", &args)?;
    if options.help {
        println!("Usage: just bundle uninstall [--prefix <absolute-path>]");
        println!();
        println!("Remove the normal Acacia application with the .NET SDK in it, the caches it");
        println!("kept beside it on Linux, its desktop entry, its NuGet source with the packages");
        println!("NuGet cached from it, and the ~/.local/bin/acacia link it made, while that link");
        println!("still points into it.");
        println!("Development slots, their command links, projects, and preferences are preserved.");
        return Ok(());
    }
    let platform = TargetPlatform::parse(host_target_platform()?)?;
    let layout = current_layout(options.prefix.as_deref(), platform)?;
    let lock = layout.lock()?;
    let uninstalled = transaction::uninstall(&layout)?;
    layout.remove_lock(lock)?;
    if uninstalled {
        refresh_linux_desktop_databases(&layout);
        println!("uninstalled Acacia from {}", layout.payload.display());
    } else {
        println!("Acacia is not installed at {}", layout.payload.display());
    }
    Ok(())
}

fn current_layout(prefix: Option<&Path>, platform: TargetPlatform) -> Result<Layout, InstallError> {
    let home = env::var_os("HOME").map(PathBuf::from);
    Layout::resolve(prefix, home.as_deref(), platform)
}

/// Best-effort refresh of XDG MIME and desktop entry caches after installing
/// or uninstalling on Linux so file managers pick up `.acaprj` associations.
fn refresh_linux_desktop_databases(layout: &Layout) {
    if !layout.platform.is_linux() {
        return;
    }
    if let Some(mime_file) = &layout.mime
        && let Some(mime_dir) = mime_file.parent().and_then(Path::parent)
        && mime_dir.is_dir()
    {
        let _ = std::process::Command::new("update-mime-database")
            .arg(mime_dir)
            .status();
    }
    if let Some(desktop_file) = &layout.desktop
        && let Some(applications_dir) = desktop_file.parent()
        && applications_dir.is_dir()
    {
        let _ = std::process::Command::new("update-desktop-database")
            .arg(applications_dir)
            .status();
    }
}

fn print_install_help(command: &str) {
    println!("Usage: just bundle {command} [options]");
    println!();
    println!("Build and install the full release application for this host.");
    println!("macOS: /Applications/acacia.app. Linux: ~/.local/share/acacia/application.");
    println!("It carries the .NET SDK it builds C# with. On Linux it keeps its caches beside");
    println!("itself in engine-cache, which reinstalling keeps and uninstalling removes.");
    println!("Its CLI is linked as ~/.local/bin/acacia unless something else is already there.");
    println!("Linux also gets an application-menu entry. Development slots and links are preserved.");
    println!("Install also replaces an existing normal installation; reinstall requires one.");
    println!();
    println!("  --prefix <absolute-path>   macOS application directory or Linux install prefix.");
    println!("  --signing-identity <id>    macOS codesign identity; overrides ACACIA_CODESIGN_IDENTITY.");
    println!("                            Without one, signs ad hoc with a warning. Checked before the build.");
    println!("  -h, --help                Show this help.");
}

#[cfg(all(test, unix))]
#[path = "tests/app_install/mod.rs"]
mod tests;
