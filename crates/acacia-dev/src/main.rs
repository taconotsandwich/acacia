use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    ffi::OsStr,
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use acacia_engine_packages::{
    catalog, catalog_hash, editor_build_profile_root, editor_cargo_features_for_packages,
    generated_cargo_features_for_context, generated_default_cargo_features_for_context,
    list_editor_build_profiles, managed_engine_package_define, managed_engine_package_defines,
    package_spec, resolve_custom_editor_build_packages, resolve_editor_build_profile,
    CargoFeatureContext, EditorPackageBuildManifest, EnginePackageSpec, ResolvedEnginePackages,
};
use serde_json::{json, Value};
#[cfg(unix)]
use std::os::unix::process::ExitStatusExt;
use toml_edit::{Array, DocumentMut, Item, Value as TomlEditValue};
use wait_timeout::ChildExt;

fn main() -> ExitCode {
    match run(env::args().skip(1).collect()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("acacia-dev: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run(mut args: Vec<String>) -> Result<(), String> {
    let Some(command) = args.first().cloned() else {
        print_help();
        return Ok(());
    };
    args.remove(0);

    match command.as_str() {
        "actions" => actions(args),
        "build-bundle" => build_bundle(args),
        "check-bindgen" => check_bindgen(),
        "coverage" => coverage(args),
        "editor-build-plan" => editor_build_plan(args),
        "engine-package-report" => engine_package_report(args),
        "engine-package-sync" => engine_package_sync(args),
        "verify" => verify(args),
        "help" | "-h" | "--help" => {
            print_help();
            Ok(())
        }
        other => Err(format!("unknown command '{other}'")),
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum HostPlatform {
    MacOs,
    Linux,
}

impl HostPlatform {
    fn detect() -> Result<Self, String> {
        match env::consts::OS {
            "macos" => {
                if env::consts::ARCH != "aarch64" {
                    return Err(format!(
                        "macOS builds require Apple Silicon arm64, got {}",
                        env::consts::ARCH
                    ));
                }
                Ok(Self::MacOs)
            }
            "linux" => Ok(Self::Linux),
            other => Err(format!(
                "unsupported OS: {other}. Supported hosts are Fedora, Ubuntu, SteamOS, and Apple Silicon macOS."
            )),
        }
    }
}

fn require_tool_in_path(tool: &str) -> Result<(), String> {
    let paths = env::var_os("PATH").ok_or_else(|| "PATH is not set".to_string())?;
    if env::split_paths(&paths).any(|path| path.join(tool).is_file()) {
        return Ok(());
    }
    Err(format!("{tool} is required"))
}

fn run_status(root: &Path, program: &str, args: &[String]) -> Result<(), String> {
    let status = Command::new(program)
        .current_dir(root)
        .args(args)
        .status()
        .map_err(|err| format!("failed to start {program}: {err}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "{program} {} failed with {}",
            args.join(" "),
            exit_status_label(status)
        ))
    }
}

fn run_capture(root: &Path, program: &str, args: &[String]) -> Result<Vec<u8>, String> {
    let output = Command::new(program)
        .current_dir(root)
        .args(args)
        .output()
        .map_err(|err| format!("failed to start {program}: {err}"))?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(format!(
            "{program} {} failed with {}{}{}",
            args.join(" "),
            exit_status_label(output.status),
            if stderr.trim().is_empty() { "" } else { ": " },
            stderr.trim()
        ))
    }
}

fn remove_dir_if_exists(path: &Path) -> Result<(), String> {
    if path.exists() {
        fs::remove_dir_all(path).map_err(|err| format!("remove {}: {err}", path.display()))?;
    }
    Ok(())
}

fn ensure_parent(path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|err| format!("create {}: {err}", parent.display()))?;
    }
    Ok(())
}

fn write_text_file(path: &Path, text: &str) -> Result<(), String> {
    ensure_parent(path)?;
    fs::write(path, text).map_err(|err| format!("write {}: {err}", path.display()))
}

fn copy_file_to_dir(source: &Path, dest_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dest_dir).map_err(|err| format!("create {}: {err}", dest_dir.display()))?;
    let file_name = source
        .file_name()
        .ok_or_else(|| format!("missing file name for {}", source.display()))?;
    let dest = dest_dir.join(file_name);
    fs::copy(source, &dest)
        .map_err(|err| format!("copy {} to {}: {err}", source.display(), dest.display()))?;
    Ok(())
}

fn copy_dir_contents(source_dir: &Path, dest_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dest_dir).map_err(|err| format!("create {}: {err}", dest_dir.display()))?;
    for entry in
        fs::read_dir(source_dir).map_err(|err| format!("read {}: {err}", source_dir.display()))?
    {
        let entry = entry.map_err(|err| format!("read {} entry: {err}", source_dir.display()))?;
        let source = entry.path();
        let dest = dest_dir.join(entry.file_name());
        if source.is_dir() {
            copy_dir_recursive(&source, &dest)?;
        } else {
            fs::copy(&source, &dest)
                .map_err(|err| format!("copy {} to {}: {err}", source.display(), dest.display()))?;
        }
    }
    Ok(())
}

fn copy_dir_recursive(source_dir: &Path, dest_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dest_dir).map_err(|err| format!("create {}: {err}", dest_dir.display()))?;
    for entry in
        fs::read_dir(source_dir).map_err(|err| format!("read {}: {err}", source_dir.display()))?
    {
        let entry = entry.map_err(|err| format!("read {} entry: {err}", source_dir.display()))?;
        let source = entry.path();
        let dest = dest_dir.join(entry.file_name());
        if source.is_dir() {
            copy_dir_recursive(&source, &dest)?;
        } else {
            fs::copy(&source, &dest)
                .map_err(|err| format!("copy {} to {}: {err}", source.display(), dest.display()))?;
        }
    }
    Ok(())
}

#[cfg(unix)]
fn symlink_file_replace(source: &Path, dest: &Path) -> Result<(), String> {
    if dest.exists() || dest.is_symlink() {
        fs::remove_file(dest).map_err(|err| format!("remove {}: {err}", dest.display()))?;
    }
    std::os::unix::fs::symlink(source, dest)
        .map_err(|err| format!("symlink {} to {}: {err}", dest.display(), source.display()))
}

#[cfg(not(unix))]
fn symlink_file_replace(source: &Path, dest: &Path) -> Result<(), String> {
    if dest.exists() {
        fs::remove_file(dest).map_err(|err| format!("remove {}: {err}", dest.display()))?;
    }
    fs::copy(source, dest)
        .map(|_| ())
        .map_err(|err| format!("copy {} to {}: {err}", source.display(), dest.display()))
}

#[cfg(unix)]
fn make_executable(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let mut permissions = fs::metadata(path)
        .map_err(|err| format!("metadata {}: {err}", path.display()))?
        .permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(path, permissions)
        .map_err(|err| format!("chmod +x {}: {err}", path.display()))
}

#[cfg(not(unix))]
fn make_executable(_path: &Path) -> Result<(), String> {
    Ok(())
}

fn build_bundle(args: Vec<String>) -> Result<(), String> {
    let options = BuildBundleOptions::parse(args)?;
    if options.help {
        print_build_bundle_help();
        return Ok(());
    }
    let root = workspace_root()?;
    require_tool_in_path("cargo")?;
    if options.bundle_profile == BundleProfile::Desktop {
        require_tool_in_path("dotnet")?;
    }
    let profile = if options.release { "release" } else { "debug" };
    let dotnet_config = if options.release { "Release" } else { "Debug" };
    let app_dir = root.join("target/dev-app/acacia.app");
    let linux_bundle_dir = root.join("target/dev-bundle/acacia");
    let headless_bundle_dir = root.join("target/dev-bundle/acacia-headless");

    if options.clean {
        remove_dir_if_exists(&app_dir)?;
        remove_dir_if_exists(&root.join("target/dev-app/acacia-launcher.app"))?;
        remove_dir_if_exists(&linux_bundle_dir)?;
        remove_dir_if_exists(&headless_bundle_dir)?;
        if options.bundle_profile == BundleProfile::Desktop {
            clean_dotnet(&root, dotnet_config)?;
        }
        let packages: &[&str] = match options.bundle_profile {
            BundleProfile::Desktop => &["acacia-editor-shell", "acacia-launcher", "acacia-cli"],
            BundleProfile::Headless => &["acacia-cli"],
        };
        for package in packages {
            run_status(
                &root,
                "cargo",
                &[
                    "clean".to_string(),
                    "-p".to_string(),
                    (*package).to_string(),
                ],
            )?;
        }
    }

    match options.bundle_profile {
        BundleProfile::Desktop => {
            let platform = HostPlatform::detect()?;
            let plan = prepare_bundle_editor_plan(&root, profile, &options.engine_packages)?;
            build_dotnet(&root, dotnet_config, &plan.managed_defines)?;
            build_editor_shell(&root, options.release, &plan.cargo_features)?;
            build_launcher_bin(&root, options.release)?;
            build_cli_bin(&root, options.release, CliBundleFeatures::Desktop)?;

            let profile_dir = cargo_target_dir(&root).join(profile);
            let editor_bin = profile_dir.join(binary_name("acacia-editor-shell"));
            let launcher_bin = profile_dir.join(binary_name("acacia-launcher"));
            let cli_bin = profile_dir.join(binary_name("acacia"));
            match platform {
                HostPlatform::MacOs => {
                    stage_macos_acacia_bundle(
                        &root,
                        &app_dir,
                        &launcher_bin,
                        &editor_bin,
                        &cli_bin,
                        dotnet_config,
                        &plan.manifest_path,
                    )?;
                    println!("bundle: {}", app_dir.display());
                }
                HostPlatform::Linux => {
                    stage_linux_acacia_bundle(
                        &root,
                        &linux_bundle_dir,
                        &launcher_bin,
                        &editor_bin,
                        &cli_bin,
                        dotnet_config,
                        &plan.manifest_path,
                    )?;
                    println!("bundle: {}", linux_bundle_dir.display());
                }
            }
        }
        BundleProfile::Headless => {
            build_cli_bin(&root, options.release, CliBundleFeatures::HeadlessBuild)?;
            let cli_bin = cargo_target_dir(&root)
                .join(profile)
                .join(binary_name("acacia"));
            stage_headless_cli_bundle(&headless_bundle_dir, &cli_bin)?;
            println!("bundle: {}", headless_bundle_dir.display());
        }
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BundleProfile {
    Desktop,
    Headless,
}

impl BundleProfile {
    fn parse(value: &str) -> Result<Self, String> {
        match value {
            "desktop" => Ok(Self::Desktop),
            "headless" => Ok(Self::Headless),
            other => Err(format!(
                "unknown bundle profile '{other}'; expected desktop or headless"
            )),
        }
    }
}

#[derive(Debug)]
struct BuildBundleOptions {
    clean: bool,
    release: bool,
    engine_packages: String,
    bundle_profile: BundleProfile,
    help: bool,
}

impl Default for BuildBundleOptions {
    fn default() -> Self {
        Self {
            clean: false,
            release: false,
            engine_packages: "full".to_string(),
            bundle_profile: BundleProfile::Desktop,
            help: false,
        }
    }
}

impl BuildBundleOptions {
    fn parse(args: Vec<String>) -> Result<Self, String> {
        let mut options = Self::default();
        let mut index = 0;
        while index < args.len() {
            let arg = &args[index];
            match arg.as_str() {
                "--clean" => options.clean = true,
                "--release" => options.release = true,
                "-h" | "--help" | "help" => options.help = true,
                "--bundle-profile" => {
                    index += 1;
                    let value = args
                        .get(index)
                        .ok_or_else(|| "--bundle-profile requires a value".to_string())?;
                    options.bundle_profile = BundleProfile::parse(value)?;
                }
                value if value.starts_with("--bundle-profile=") => {
                    options.bundle_profile =
                        BundleProfile::parse(&value["--bundle-profile=".len()..])?;
                }
                "--engine-packages" => {
                    index += 1;
                    options.engine_packages = args
                        .get(index)
                        .ok_or_else(|| "--engine-packages requires a value".to_string())?
                        .clone();
                }
                value if value.starts_with("--engine-packages=") => {
                    options.engine_packages = value["--engine-packages=".len()..].to_string();
                }
                other => return Err(format!("unknown build-bundle option '{other}'")),
            }
            index += 1;
        }
        Ok(options)
    }
}

fn print_build_bundle_help() {
    println!("Usage: acacia-dev build-bundle [options]");
    println!();
    println!("Builds Acacia desktop or headless CLI bundles.");
    println!(
        "desktop: launcher + editor + CLI for Fedora, Ubuntu, SteamOS, or Apple Silicon macOS."
    );
    println!("headless: build-only CLI staged at target/dev-bundle/acacia-headless.");
    println!("desktop macOS stages target/dev-app/acacia.app. Desktop Linux stages target/dev-bundle/acacia.");
    println!();
    println!("Options:");
    println!("  --clean                         Clean bundle build artifacts before building.");
    println!("  --release                       Build release artifacts.");
    println!("  --bundle-profile <profile>      desktop (default) or headless.");
    println!("  --engine-packages <selection>   Editor package profile or comma-separated package ids. Defaults to full.");
    println!("  -h, --help                      Show this help.");
}

struct BundleEditorPlan {
    manifest_path: PathBuf,
    managed_defines: String,
    cargo_features: Vec<String>,
}

fn prepare_bundle_editor_plan(
    root: &Path,
    profile: &str,
    engine_packages: &str,
) -> Result<BundleEditorPlan, String> {
    let plan_dir = root.join("target/editor-build-plan").join(profile);
    let manifest_path = plan_dir.join("editor-package-build.json");
    let plan = resolve_editor_build_plan(&editor_build_profile_root(root), engine_packages)?;
    let manifest_text = serde_json::to_string_pretty(&plan.manifest)
        .map_err(|err| format!("serialize editor package build manifest: {err}"))?;
    write_text_file(&manifest_path, &manifest_text)?;
    Ok(BundleEditorPlan {
        manifest_path,
        managed_defines: managed_engine_package_defines(&plan.packages),
        cargo_features: editor_cargo_features_for_packages(&plan.packages),
    })
}

fn build_editor_shell(root: &Path, release: bool, cargo_features: &[String]) -> Result<(), String> {
    let mut args = vec![
        "build".to_string(),
        "-p".to_string(),
        "acacia-editor-shell".to_string(),
        "--no-default-features".to_string(),
    ];
    if release {
        args.push("--release".to_string());
    }
    if !cargo_features.is_empty() {
        args.push("--features".to_string());
        args.push(cargo_features.join(","));
    }
    run_status(root, "cargo", &args)
}

fn build_launcher_bin(root: &Path, release: bool) -> Result<(), String> {
    let mut args = vec![
        "build".to_string(),
        "-p".to_string(),
        "acacia-launcher".to_string(),
    ];
    if release {
        args.push("--release".to_string());
    }
    run_status(root, "cargo", &args)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CliBundleFeatures {
    Desktop,
    HeadlessBuild,
}

fn build_cli_bin(
    root: &Path,
    release: bool,
    bundle_features: CliBundleFeatures,
) -> Result<(), String> {
    let mut args = vec![
        "build".to_string(),
        "-p".to_string(),
        "acacia-cli".to_string(),
    ];
    if release {
        args.push("--release".to_string());
    }
    if bundle_features == CliBundleFeatures::HeadlessBuild {
        args.push("--no-default-features".to_string());
        args.push("--features".to_string());
        args.push("build".to_string());
    }
    run_status(root, "cargo", &args)
}

fn cargo_target_dir(root: &Path) -> PathBuf {
    match env::var_os("CARGO_TARGET_DIR").map(PathBuf::from) {
        Some(path) if path.is_absolute() => path,
        Some(path) => root.join(path),
        None => root.join("target"),
    }
}

fn binary_name(base: &str) -> String {
    if cfg!(windows) {
        format!("{base}.exe")
    } else {
        base.to_string()
    }
}

fn msbuild_property_value(value: &str) -> String {
    value.replace(';', "%3B")
}

fn clean_dotnet(root: &Path, dotnet_config: &str) -> Result<(), String> {
    for project in [
        "dotnet/Acacia/SourceGenerator/Acacia.SourceGenerator.csproj",
        "dotnet/Acacia/Engine/Acacia.Engine.csproj",
        "dotnet/Acacia/Editor/Acacia.Editor.csproj",
        "dotnet/Acacia/FieldScanner/FieldScanner.csproj",
    ] {
        run_status(
            root,
            "dotnet",
            &[
                "clean".to_string(),
                root.join(project).display().to_string(),
                "-c".to_string(),
                dotnet_config.to_string(),
                "--nologo".to_string(),
                "-v".to_string(),
                "quiet".to_string(),
            ],
        )?;
    }
    Ok(())
}

fn build_dotnet(root: &Path, dotnet_config: &str, managed_defines: &str) -> Result<(), String> {
    run_status(
        root,
        "dotnet",
        &[
            "build".to_string(),
            root.join("dotnet/Acacia/SourceGenerator/Acacia.SourceGenerator.csproj")
                .display()
                .to_string(),
            "-c".to_string(),
            dotnet_config.to_string(),
            "--nologo".to_string(),
            "-v".to_string(),
            "quiet".to_string(),
        ],
    )?;
    for project in [
        "dotnet/Acacia/Engine/Acacia.Engine.csproj",
        "dotnet/Acacia/Editor/Acacia.Editor.csproj",
    ] {
        let mut args = vec![
            "build".to_string(),
            root.join(project).display().to_string(),
            "-c".to_string(),
            dotnet_config.to_string(),
            "--nologo".to_string(),
            "-v".to_string(),
            "quiet".to_string(),
            "-p:AcaciaEditor=true".to_string(),
        ];
        if !managed_defines.is_empty() {
            args.push(format!(
                "-p:AcaciaEnginePackageDefines={}",
                msbuild_property_value(managed_defines)
            ));
        }
        run_status(root, "dotnet", &args)?;
    }
    run_status(
        root,
        "dotnet",
        &[
            "build".to_string(),
            root.join("dotnet/Acacia/FieldScanner/FieldScanner.csproj")
                .display()
                .to_string(),
            "-c".to_string(),
            dotnet_config.to_string(),
            "--nologo".to_string(),
            "-v".to_string(),
            "quiet".to_string(),
        ],
    )
}

fn copy_dotnet_bundle(root: &Path, bundle_dir: &Path, dotnet_config: &str) -> Result<(), String> {
    remove_dir_if_exists(bundle_dir)?;
    fs::create_dir_all(bundle_dir)
        .map_err(|err| format!("create {}: {err}", bundle_dir.display()))?;
    let engine_dir = root
        .join("dotnet/Acacia/Engine/bin")
        .join(dotnet_config)
        .join("net10.0");
    let editor_dir = root
        .join("dotnet/Acacia/Editor/bin")
        .join(dotnet_config)
        .join("net10.0");
    let source_generator_dir = root
        .join("dotnet/Acacia/SourceGenerator/bin")
        .join(dotnet_config)
        .join("netstandard2.0");
    let field_scanner_dir = root
        .join("dotnet/Acacia/FieldScanner/bin")
        .join(dotnet_config)
        .join("net10.0");
    for file in [
        engine_dir.join("Acacia.Engine.dll"),
        editor_dir.join("Acacia.Editor.dll"),
        editor_dir.join("Acacia.Editor.deps.json"),
        editor_dir.join("Acacia.Editor.runtimeconfig.json"),
        source_generator_dir.join("Acacia.SourceGenerator.dll"),
    ] {
        copy_file_to_dir(&file, bundle_dir)?;
    }
    copy_dir_contents(&field_scanner_dir, bundle_dir)
}

fn stage_editor_package_manifest(resources_dir: &Path, manifest_path: &Path) -> Result<(), String> {
    fs::create_dir_all(resources_dir)
        .map_err(|err| format!("create {}: {err}", resources_dir.display()))?;
    fs::copy(
        manifest_path,
        resources_dir.join("editor-package-build.json"),
    )
    .map_err(|err| format!("copy {}: {err}", manifest_path.display()))?;
    Ok(())
}

fn stage_macos_acacia_bundle(
    root: &Path,
    app_dir: &Path,
    launcher_bin: &Path,
    editor_bin: &Path,
    cli_bin: &Path,
    dotnet_config: &str,
    manifest_path: &Path,
) -> Result<(), String> {
    if !launcher_bin.is_file() {
        return Err(format!(
            "missing launcher binary: {}",
            launcher_bin.display()
        ));
    }
    if !editor_bin.is_file() {
        return Err(format!("missing editor binary: {}", editor_bin.display()));
    }
    if !cli_bin.is_file() {
        return Err(format!("missing CLI binary: {}", cli_bin.display()));
    }
    let macos_dir = app_dir.join("Contents/MacOS");
    let resources_dir = app_dir.join("Contents/Resources");
    fs::create_dir_all(&macos_dir)
        .map_err(|err| format!("create {}: {err}", macos_dir.display()))?;
    fs::create_dir_all(&resources_dir)
        .map_err(|err| format!("create {}: {err}", resources_dir.display()))?;
    symlink_file_replace(launcher_bin, &macos_dir.join("acacia-launcher-bin"))?;
    symlink_file_replace(editor_bin, &macos_dir.join("acacia-editor-shell"))?;
    symlink_file_replace(cli_bin, &macos_dir.join("acacia-cli"))?;
    copy_dotnet_bundle(root, &app_dir.join("Contents/lib/dotnet"), dotnet_config)?;
    stage_editor_package_manifest(&resources_dir, manifest_path)?;
    write_text_file(&app_dir.join("Contents/Info.plist"), BUNDLE_INFO_PLIST)?;
    write_text_file(&app_dir.join("Contents/PkgInfo"), "APPL????\n")?;
    let wrapper = format!(
        "#!/usr/bin/env bash\nset -euo pipefail\ncd \"{}\"\nexec \"$(dirname \"${{BASH_SOURCE[0]}}\")/acacia-launcher-bin\"\n",
        root.display()
    );
    let wrapper_path = macos_dir.join("acacia");
    write_text_file(&wrapper_path, &wrapper)?;
    make_executable(&wrapper_path)
}

fn stage_linux_acacia_bundle(
    root: &Path,
    bundle_dir: &Path,
    launcher_bin: &Path,
    editor_bin: &Path,
    cli_bin: &Path,
    dotnet_config: &str,
    manifest_path: &Path,
) -> Result<(), String> {
    if !launcher_bin.is_file() {
        return Err(format!(
            "missing launcher binary: {}",
            launcher_bin.display()
        ));
    }
    if !editor_bin.is_file() {
        return Err(format!("missing editor binary: {}", editor_bin.display()));
    }
    if !cli_bin.is_file() {
        return Err(format!("missing CLI binary: {}", cli_bin.display()));
    }
    let bin_dir = bundle_dir.join("bin");
    let resources_dir = bundle_dir.join("resources");
    fs::create_dir_all(&bin_dir).map_err(|err| format!("create {}: {err}", bin_dir.display()))?;
    fs::create_dir_all(&resources_dir)
        .map_err(|err| format!("create {}: {err}", resources_dir.display()))?;
    symlink_file_replace(launcher_bin, &bin_dir.join("acacia-launcher"))?;
    symlink_file_replace(editor_bin, &bin_dir.join("acacia-editor-shell"))?;
    symlink_file_replace(cli_bin, &bin_dir.join("acacia"))?;
    copy_dotnet_bundle(root, &bundle_dir.join("lib/dotnet"), dotnet_config)?;
    stage_editor_package_manifest(&bin_dir, manifest_path)?;
    stage_editor_package_manifest(&resources_dir, manifest_path)
}

fn stage_headless_cli_bundle(bundle_dir: &Path, cli_bin: &Path) -> Result<(), String> {
    if !cli_bin.is_file() {
        return Err(format!("missing CLI binary: {}", cli_bin.display()));
    }
    let bin_dir = bundle_dir.join("bin");
    fs::create_dir_all(&bin_dir).map_err(|err| format!("create {}: {err}", bin_dir.display()))?;
    symlink_file_replace(cli_bin, &bin_dir.join(binary_name("acacia")))
}

const BUNDLE_INFO_PLIST: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleDisplayName</key>
	<string>Acacia</string>
	<key>CFBundleExecutable</key>
	<string>acacia</string>
	<key>CFBundleIdentifier</key>
	<string>dev.acacia</string>
	<key>CFBundleName</key>
	<string>Acacia</string>
	<key>CFBundlePackageType</key>
	<string>APPL</string>
	<key>CFBundleShortVersionString</key>
	<string>0.1.0</string>
	<key>CFBundleVersion</key>
	<string>1</string>
	<key>LSMinimumSystemVersion</key>
	<string>13.0</string>
	<key>NSDesktopFolderUsageDescription</key>
	<string>Acacia opens and manages local project folders.</string>
	<key>NSDocumentsFolderUsageDescription</key>
	<string>Acacia opens and manages local project folders.</string>
	<key>NSDownloadsFolderUsageDescription</key>
	<string>Acacia opens and manages local project folders.</string>
	<key>NSRemovableVolumesUsageDescription</key>
	<string>Acacia opens and manages local project folders.</string>
</dict>
</plist>
"#;

fn coverage(args: Vec<String>) -> Result<(), String> {
    let options = CoverageOptions::parse(args)?;
    if options.help {
        print_coverage_help();
        return Ok(());
    }
    let root = workspace_root()?;
    let coverage_dir = root.join("coverage");
    if options.run_rust {
        run_rust_coverage(&root, &coverage_dir, &options)?;
    }
    if options.run_dotnet {
        run_dotnet_coverage(&root, &coverage_dir)?;
    }
    if options.open_html {
        let index = coverage_dir.join("rust/html/index.html");
        if index.is_file() {
            open_path_best_effort(&index);
        }
    }
    println!();
    println!(
        "==> Coverage complete. Reports in: {}",
        coverage_dir.display()
    );
    Ok(())
}

#[derive(Debug)]
struct CoverageOptions {
    run_rust: bool,
    run_dotnet: bool,
    emit_html: bool,
    open_html: bool,
    rust_package: Option<String>,
    help: bool,
}

impl Default for CoverageOptions {
    fn default() -> Self {
        Self {
            run_rust: true,
            run_dotnet: true,
            emit_html: false,
            open_html: false,
            rust_package: None,
            help: false,
        }
    }
}

impl CoverageOptions {
    fn parse(args: Vec<String>) -> Result<Self, String> {
        let mut options = Self::default();
        let mut index = 0;
        while index < args.len() {
            let arg = &args[index];
            match arg.as_str() {
                "--rust-only" => options.run_dotnet = false,
                "--dotnet-only" => options.run_rust = false,
                "--html" => options.emit_html = true,
                "--open" => {
                    options.emit_html = true;
                    options.open_html = true;
                }
                "-h" | "--help" | "help" => options.help = true,
                "-p" | "--package" => {
                    index += 1;
                    options.rust_package = Some(
                        args.get(index)
                            .ok_or_else(|| "--package needs a crate name".to_string())?
                            .clone(),
                    );
                }
                other => return Err(format!("unknown coverage option '{other}'")),
            }
            index += 1;
        }
        Ok(options)
    }
}

fn print_coverage_help() {
    println!("Usage: acacia-dev coverage [options]");
    println!();
    println!("Measures test coverage for the Rust workspace and the C# test projects.");
    println!("Report-only: this command never fails because coverage is low.");
    println!();
    println!("Options:");
    println!("  --rust-only        Only run Rust (cargo-llvm-cov) coverage.");
    println!("  --dotnet-only      Only run C# (coverlet) coverage.");
    println!("  -p, --package <c>  Limit Rust coverage to one crate (e.g. acacia-node).");
    println!("  --html             Also emit an HTML report (Rust) for local browsing.");
    println!("  --open             Open the Rust HTML report when done (implies --html).");
    println!("  -h, --help         Show this help.");
}

fn run_rust_coverage(
    root: &Path,
    coverage_dir: &Path,
    options: &CoverageOptions,
) -> Result<(), String> {
    require_tool_in_path("cargo-llvm-cov")?;
    println!();
    println!("==> Rust coverage (cargo-llvm-cov)");
    let rust_out = coverage_dir.join("rust");
    fs::create_dir_all(&rust_out).map_err(|err| format!("create {}: {err}", rust_out.display()))?;
    run_status(
        root,
        "cargo",
        &["llvm-cov".into(), "clean".into(), "--workspace".into()],
    )?;
    let mut scope = if let Some(package) = &options.rust_package {
        vec!["--package".to_string(), package.clone()]
    } else {
        vec!["--workspace".to_string()]
    };
    let mut no_report = vec!["llvm-cov".to_string(), "--no-report".to_string()];
    no_report.append(&mut scope);
    run_status(root, "cargo", &no_report)?;
    run_status(
        root,
        "cargo",
        &[
            "llvm-cov".into(),
            "report".into(),
            "--ignore-filename-regex".into(),
            COVERAGE_IGNORE_REGEX.into(),
            "--lcov".into(),
            "--output-path".into(),
            rust_out.join("lcov.info").display().to_string(),
        ],
    )?;
    let summary = run_capture(
        root,
        "cargo",
        &[
            "llvm-cov".into(),
            "report".into(),
            "--ignore-filename-regex".into(),
            COVERAGE_IGNORE_REGEX.into(),
            "--summary-only".into(),
        ],
    )?;
    std::io::stdout()
        .write_all(&summary)
        .map_err(|err| format!("write coverage summary to stdout: {err}"))?;
    fs::write(rust_out.join("summary.txt"), &summary)
        .map_err(|err| format!("write rust coverage summary: {err}"))?;
    if options.emit_html {
        run_status(
            root,
            "cargo",
            &[
                "llvm-cov".into(),
                "report".into(),
                "--ignore-filename-regex".into(),
                COVERAGE_IGNORE_REGEX.into(),
                "--html".into(),
                "--output-dir".into(),
                rust_out.join("html").display().to_string(),
            ],
        )?;
        println!(
            "HTML report: {}",
            rust_out.join("html/index.html").display()
        );
    }
    Ok(())
}

const COVERAGE_IGNORE_REGEX: &str = "(bindings/output/|crates/acacia-bindgen/|-derive/|/tests?/)";

fn run_dotnet_coverage(root: &Path, coverage_dir: &Path) -> Result<(), String> {
    require_tool_in_path("dotnet")?;
    println!();
    println!("==> C# coverage (coverlet)");
    let dotnet_out = coverage_dir.join("dotnet");
    fs::create_dir_all(&dotnet_out)
        .map_err(|err| format!("create {}: {err}", dotnet_out.display()))?;
    println!();
    println!("==> Building acacia-net cdylib (ffi feature) for C# FFI tests");
    run_status(
        root,
        "cargo",
        &[
            "build".into(),
            "-p".into(),
            "acacia-net".into(),
            "--features".into(),
            "ffi".into(),
        ],
    )?;
    for project in [
        "dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj",
        "dotnet/Acacia/Editor/Tests/Acacia.Editor.Tests.csproj",
        "dotnet/Acacia/FieldScanner/Tests/ScannerTests.csproj",
    ] {
        println!();
        println!("==> dotnet test: {project}");
        run_status(
            root,
            "dotnet",
            &[
                "test".into(),
                project.into(),
                "--collect:XPlat Code Coverage".into(),
                "--settings".into(),
                root.join("dotnet/coverlet.runsettings")
                    .display()
                    .to_string(),
                "--results-directory".into(),
                dotnet_out.display().to_string(),
            ],
        )?;
    }
    println!("Cobertura reports under: {}", dotnet_out.display());
    Ok(())
}

fn open_path_best_effort(path: &Path) {
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let _ = Command::new(opener).arg(path).status();
}

fn verify(args: Vec<String>) -> Result<(), String> {
    let options = VerifyOptions::parse(args)?;
    if options.actions {
        if options.json {
            println!("{}", actions_json());
        } else {
            print_actions(false);
        }
        return Ok(());
    }
    if options.help {
        print_verify_help();
        return Ok(());
    }

    let steps = filter_steps(options.tier.steps(), &options.only, &options.skip)?;
    if options.json {
        println!("{}", verify_plan_json(options.tier, &steps, &options));
    } else {
        print_tier_with_options(options.tier, &steps, &options);
    }
    if options.list || options.dry_run {
        return Ok(());
    }

    let root = workspace_root()?;
    let log_dir = options
        .log_dir
        .clone()
        .unwrap_or_else(|| default_log_dir(&root, options.tier));
    std::fs::create_dir_all(&log_dir)
        .map_err(|err| format!("create verifier log dir {}: {err}", log_dir.display()))?;

    let started = Instant::now();
    let mut reports = Vec::new();

    for (index, step) in steps.iter().enumerate() {
        if !options.json {
            println!();
            println!(
                "[{}/{}] {}",
                index + 1,
                steps.len(),
                step.display_with_timeout(options.effective_timeout(step))
            );
        }
        let report = step.run(
            &root,
            &StepRunConfig {
                index,
                timeout: options.effective_timeout(step),
                log_dir: Some(&log_dir),
            },
        )?;
        if !options.json {
            print_step_report(&report);
        }
        let stop = report.outcome.blocks_success(options.tier) && !options.keep_going;
        reports.push(report);
        if stop {
            break;
        }
    }

    let summary = VerifySummary {
        tier: options.tier,
        duration: started.elapsed(),
        log_dir,
        reports,
    };
    if options.json {
        println!("{}", summary.to_json());
    } else {
        print_summary(&summary);
    }

    if summary.passed() {
        Ok(())
    } else {
        Err(summary.failure_message())
    }
}

fn print_help() {
    println!("acacia-dev");
    println!();
    println!("  acacia-dev actions [--coverage|--json]");
    println!("  acacia-dev build-bundle [--bundle-profile desktop|headless] [--clean] [--release] [--engine-packages <profile|package-list>]");
    println!("  acacia-dev check-bindgen");
    println!("  acacia-dev coverage [--rust-only|--dotnet-only] [--html] [--open]");
    println!("  acacia-dev editor-build-plan [--engine-packages <profile|package-list>] [--manifest-out <path>] [--format json|shell]");
    println!("  acacia-dev engine-package-report [--json]");
    println!("  acacia-dev engine-package-sync [--check|--write|--json]");
    println!("  acacia-dev verify [fast|editor|replay|ui-doc|input|viewport|tilemap|coreclr|gpu|gpu-runtime|gpu-readback|gpu-shell|ui-linux|ui-mac|dogfood|dogfood-runtime|release|build-matrix|device-smoke|mac|linux|android|all-available|all-strict|all] [--list|--dry-run|--keep-going|--json|--only <text>|--skip <text>|--timeout <seconds>|--log-dir <path>|--actions]");
}

fn engine_package_report(args: Vec<String>) -> Result<(), String> {
    let Some(json) = parse_json_only_command("engine-package-report", args)? else {
        return Ok(());
    };
    let root = workspace_root()?;
    let reports = engine_package_contract_report(&root)?;
    let ok = reports.iter().all(|report| report.mismatches.is_empty());

    if json {
        println!(
            "{}",
            json!({
                "ok": ok,
                "contexts": reports.iter().map(|report| {
                    json!({
                        "name": report.name,
                        "manifest": report.manifest.display().to_string(),
                        "mismatches": report.mismatches,
                    })
                }).collect::<Vec<_>>()
            })
        );
    } else {
        println!(
            "engine package compile contract: {}",
            if ok { "ok" } else { "mismatch" }
        );
        for report in &reports {
            if report.mismatches.is_empty() {
                println!("  {}: ok", report.name);
            } else {
                println!("  {}:", report.name);
                for mismatch in &report.mismatches {
                    println!("    - {mismatch}");
                }
            }
        }
    }

    if ok {
        Ok(())
    } else {
        Err("engine package compile contract mismatch".to_string())
    }
}

fn parse_json_only_command(name: &str, args: Vec<String>) -> Result<Option<bool>, String> {
    let mut json = false;
    for arg in args {
        match arg.as_str() {
            "--json" => json = true,
            "help" | "-h" | "--help" => {
                println!("acacia-dev {name}");
                println!();
                println!("  --json  output machine-readable report");
                return Ok(None);
            }
            other => return Err(format!("unknown {name} option '{other}'")),
        }
    }
    Ok(Some(json))
}

#[derive(Debug)]
struct EnginePackageContextReport {
    name: &'static str,
    manifest: PathBuf,
    mismatches: Vec<String>,
}

#[derive(Clone, Copy, Debug)]
struct EnginePackageFeatureContext {
    name: &'static str,
    context: CargoFeatureContext,
    manifest: &'static str,
}

#[derive(Debug)]
struct EnginePackageSyncReport {
    name: &'static str,
    manifest: PathBuf,
    mismatches: Vec<String>,
    updated: bool,
}

const ENGINE_PACKAGE_FEATURE_CONTEXTS: &[EnginePackageFeatureContext] = &[
    EnginePackageFeatureContext {
        name: "runtime",
        context: CargoFeatureContext::Runtime,
        manifest: "crates/acacia-runtime/Cargo.toml",
    },
    EnginePackageFeatureContext {
        name: "import",
        context: CargoFeatureContext::Import,
        manifest: "crates/acacia-import/Cargo.toml",
    },
    EnginePackageFeatureContext {
        name: "scripting",
        context: CargoFeatureContext::Scripting,
        manifest: "crates/acacia-scripting/Cargo.toml",
    },
    EnginePackageFeatureContext {
        name: "scripting-ffi",
        context: CargoFeatureContext::ScriptingFfi,
        manifest: "crates/acacia-scripting-ffi/Cargo.toml",
    },
    EnginePackageFeatureContext {
        name: "editor",
        context: CargoFeatureContext::Editor,
        manifest: "crates/acacia-editor/Cargo.toml",
    },
    EnginePackageFeatureContext {
        name: "editor-manifest",
        context: CargoFeatureContext::EditorManifest,
        manifest: "crates/acacia-editor-manifest/Cargo.toml",
    },
    EnginePackageFeatureContext {
        name: "editor-runtime",
        context: CargoFeatureContext::EditorRuntime,
        manifest: "crates/acacia-editor-runtime/Cargo.toml",
    },
    EnginePackageFeatureContext {
        name: "editor-shell",
        context: CargoFeatureContext::EditorShell,
        manifest: "crates/acacia-editor-shell/Cargo.toml",
    },
];

fn engine_package_contract_report(root: &Path) -> Result<Vec<EnginePackageContextReport>, String> {
    let mut reports = engine_package_sync_reports(root, false)?
        .into_iter()
        .map(|report| {
            Ok(EnginePackageContextReport {
                name: report.name,
                manifest: report.manifest,
                mismatches: report.mismatches,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    reports.push(editor_build_profile_contract_report(root)?);
    reports.push(managed_define_contract_report(root)?);
    reports.push(cargo_dependency_entry_contract_report(root)?);
    reports.push(engine_dependency_model_contract_report(root)?);
    Ok(reports)
}

#[derive(Debug)]
struct CargoDependencyInfo {
    optional: bool,
    path: Option<PathBuf>,
}

#[derive(Debug)]
struct CargoManifestInfo {
    features: BTreeMap<String, Vec<String>>,
    dependencies: BTreeMap<String, CargoDependencyInfo>,
}

fn cargo_dependency_entry_contract_report(
    root: &Path,
) -> Result<EnginePackageContextReport, String> {
    let mut mismatches = Vec::new();
    let mut target_feature_cache = BTreeMap::<PathBuf, BTreeSet<String>>::new();

    for context in ENGINE_PACKAGE_FEATURE_CONTEXTS {
        let manifest_path = root.join(context.manifest);
        let manifest = read_cargo_manifest_info(&manifest_path)?;
        for generated in generated_cargo_features_for_context(context.context) {
            for entry in &generated.entries {
                validate_generated_feature_entry(
                    &manifest_path,
                    &manifest,
                    &generated.name,
                    entry,
                    &mut target_feature_cache,
                    &mut mismatches,
                )?;
            }
        }
    }

    Ok(EnginePackageContextReport {
        name: "cargo-dependency-entries",
        manifest: root.join("crates"),
        mismatches,
    })
}

fn read_cargo_manifest_info(path: &Path) -> Result<CargoManifestInfo, String> {
    let text =
        std::fs::read_to_string(path).map_err(|err| format!("read {}: {err}", path.display()))?;
    let manifest = text
        .parse::<toml::Value>()
        .map_err(|err| format!("parse {}: {err}", path.display()))?;
    Ok(CargoManifestInfo {
        features: read_cargo_features_from_text(path, &text)?,
        dependencies: read_cargo_dependencies(path, &manifest)?,
    })
}

fn read_cargo_manifest_info_optional_features(path: &Path) -> Result<CargoManifestInfo, String> {
    let text =
        std::fs::read_to_string(path).map_err(|err| format!("read {}: {err}", path.display()))?;
    let manifest = text
        .parse::<toml::Value>()
        .map_err(|err| format!("parse {}: {err}", path.display()))?;
    let features = if manifest
        .get("features")
        .and_then(toml::Value::as_table)
        .is_some()
    {
        read_cargo_features_from_text(path, &text)?
    } else {
        BTreeMap::new()
    };
    Ok(CargoManifestInfo {
        features,
        dependencies: read_cargo_dependencies(path, &manifest)?,
    })
}

fn read_cargo_dependencies(
    path: &Path,
    manifest: &toml::Value,
) -> Result<BTreeMap<String, CargoDependencyInfo>, String> {
    let mut dependencies = BTreeMap::new();
    let Some(table) = manifest.get("dependencies").and_then(toml::Value::as_table) else {
        return Ok(dependencies);
    };
    for (name, value) in table {
        let info = match value {
            toml::Value::String(_) => CargoDependencyInfo {
                optional: false,
                path: None,
            },
            toml::Value::Table(table) => CargoDependencyInfo {
                optional: table
                    .get("optional")
                    .and_then(toml::Value::as_bool)
                    .unwrap_or(false),
                path: table
                    .get("path")
                    .and_then(toml::Value::as_str)
                    .map(|value| {
                        path.parent()
                            .unwrap_or_else(|| Path::new(""))
                            .join(value)
                            .join("Cargo.toml")
                    }),
            },
            other => {
                return Err(format!(
                    "dependency {name} in {} has unsupported TOML value {other:?}",
                    path.display()
                ))
            }
        };
        dependencies.insert(name.clone(), info);
    }
    Ok(dependencies)
}

fn validate_generated_feature_entry(
    source_manifest: &Path,
    manifest: &CargoManifestInfo,
    feature: &str,
    entry: &str,
    target_feature_cache: &mut BTreeMap<PathBuf, BTreeSet<String>>,
    mismatches: &mut Vec<String>,
) -> Result<(), String> {
    if let Some(dep) = entry.strip_prefix("dep:") {
        match manifest.dependencies.get(dep) {
            Some(info) if info.optional => {}
            Some(_) => mismatches.push(format!(
                "{} feature {feature} uses {entry}, but dependency {dep} is not optional",
                source_manifest.display()
            )),
            None => mismatches.push(format!(
                "{} feature {feature} uses {entry}, but dependency {dep} is not declared",
                source_manifest.display()
            )),
        }
        return Ok(());
    }

    if let Some((dep, dep_feature)) = entry.split_once('/') {
        let (dep, weak) = dep
            .strip_suffix('?')
            .map_or((dep, false), |dep| (dep, true));
        match manifest.dependencies.get(dep) {
            Some(info) => {
                if weak && !info.optional {
                    mismatches.push(format!(
                        "{} feature {feature} weak-forwards {entry}, but dependency {dep} is not optional",
                        source_manifest.display()
                    ));
                }
                if dep == "acacia-editor" && !weak && feature != "editor-package-acacia-editor" {
                    mismatches.push(format!(
                        "{} feature {feature} strongly enables acacia-editor through {entry}; use acacia-editor?/feature so the editor package remains optional",
                        source_manifest.display()
                    ));
                }
                if let Some(target_manifest) = &info.path {
                    let target_features =
                        read_target_feature_names(target_manifest, target_feature_cache)?;
                    if !target_features.contains(dep_feature) {
                        mismatches.push(format!(
                            "{} feature {feature} forwards {entry}, but {} has no feature {dep_feature}",
                            source_manifest.display(),
                            target_manifest.display()
                        ));
                    }
                }
            }
            None => mismatches.push(format!(
                "{} feature {feature} forwards {entry}, but dependency {dep} is not declared",
                source_manifest.display()
            )),
        }
        return Ok(());
    }

    if !manifest.features.contains_key(entry) {
        mismatches.push(format!(
            "{} feature {feature} includes local feature {entry}, but it is not declared",
            source_manifest.display()
        ));
    }
    Ok(())
}

fn read_target_feature_names(
    target_manifest: &Path,
    cache: &mut BTreeMap<PathBuf, BTreeSet<String>>,
) -> Result<BTreeSet<String>, String> {
    let target_manifest = target_manifest
        .canonicalize()
        .unwrap_or_else(|_| target_manifest.to_path_buf());
    if let Some(features) = cache.get(&target_manifest) {
        return Ok(features.clone());
    }
    let text = std::fs::read_to_string(&target_manifest)
        .map_err(|err| format!("read {}: {err}", target_manifest.display()))?;
    let features = read_cargo_features_from_text(&target_manifest, &text)?
        .into_keys()
        .collect::<BTreeSet<_>>();
    cache.insert(target_manifest, features.clone());
    Ok(features)
}

fn engine_dependency_model_contract_report(
    root: &Path,
) -> Result<EnginePackageContextReport, String> {
    let mut mismatches = Vec::new();
    let package_ids = catalog()
        .iter()
        .map(|spec| spec.id)
        .collect::<BTreeSet<_>>();

    validate_catalog_requires_in_generated_features(&mut mismatches);
    validate_source_crate_dependencies_match_catalog(root, &package_ids, &mut mismatches)?;

    Ok(EnginePackageContextReport {
        name: "engine-dependency-model",
        manifest: root.join("crates/acacia-engine-packages/catalog/packages.toml"),
        mismatches,
    })
}

fn validate_catalog_requires_in_generated_features(mismatches: &mut Vec<String>) {
    for context in ENGINE_PACKAGE_FEATURE_CONTEXTS {
        let generated = generated_cargo_features_for_context(context.context)
            .into_iter()
            .map(|feature| {
                (
                    feature.name.to_string(),
                    feature.entries.iter().cloned().collect::<BTreeSet<_>>(),
                )
            })
            .collect::<BTreeMap<_, _>>();
        for spec in catalog() {
            for feature in package_features_for_context(spec, context.context) {
                let Some(entries) = generated.get(*feature) else {
                    continue;
                };
                for required in spec.requires {
                    let Some(required_spec) = package_spec(required) else {
                        continue;
                    };
                    for required_feature in
                        package_features_for_context(required_spec, context.context)
                    {
                        if !entries.contains(*required_feature) {
                            mismatches.push(format!(
                                "{} feature {feature} does not enable required package feature {required_feature}",
                                context.name
                            ));
                        }
                    }
                }
            }
        }
    }
}

fn validate_source_crate_dependencies_match_catalog(
    root: &Path,
    package_ids: &BTreeSet<&'static str>,
    mismatches: &mut Vec<String>,
) -> Result<(), String> {
    for spec in catalog() {
        let manifest_path = root.join("crates").join(spec.id).join("Cargo.toml");
        if !manifest_path.exists() {
            continue;
        }
        let manifest = read_cargo_manifest_info_optional_features(&manifest_path)?;
        let allowed = package_dependency_closure(spec.id);
        let mut source_edges = BTreeSet::<String>::new();
        for (dependency, info) in &manifest.dependencies {
            if package_ids.contains(dependency.as_str()) && !info.optional {
                source_edges.insert(dependency.clone());
            }
        }
        if spec.id != "acacia-editor" {
            collect_default_activated_engine_dependencies(
                &manifest,
                package_ids,
                &mut source_edges,
            );
        }
        for dependency in source_edges {
            if dependency == spec.id {
                continue;
            }
            if !allowed.contains(dependency.as_str()) {
                mismatches.push(format!(
                    "source crate {} depends on engine package {dependency}, but {dependency} is not in the catalog requires closure for {}",
                    spec.id, spec.id
                ));
            }
        }
    }
    Ok(())
}

fn collect_default_activated_engine_dependencies(
    manifest: &CargoManifestInfo,
    package_ids: &BTreeSet<&'static str>,
    output: &mut BTreeSet<String>,
) {
    let mut seen = BTreeSet::new();
    collect_feature_activated_engine_dependencies(
        "default",
        manifest,
        package_ids,
        &mut seen,
        output,
    );
}

fn collect_feature_activated_engine_dependencies(
    feature: &str,
    manifest: &CargoManifestInfo,
    package_ids: &BTreeSet<&'static str>,
    seen: &mut BTreeSet<String>,
    output: &mut BTreeSet<String>,
) {
    if !seen.insert(feature.to_string()) {
        return;
    }
    let Some(entries) = manifest.features.get(feature) else {
        return;
    };
    for entry in entries {
        if let Some(dependency) = entry.strip_prefix("dep:") {
            if package_ids.contains(dependency) {
                output.insert(dependency.to_string());
            }
            continue;
        }
        if let Some((dependency, _)) = entry.split_once('/') {
            let dependency = dependency.strip_suffix('?').unwrap_or(dependency);
            if package_ids.contains(dependency) {
                output.insert(dependency.to_string());
            }
            continue;
        }
        collect_feature_activated_engine_dependencies(entry, manifest, package_ids, seen, output);
    }
}

fn package_dependency_closure(package_id: &str) -> BTreeSet<&'static str> {
    let mut visited = BTreeSet::new();
    let mut stack = package_spec(package_id)
        .map(|spec| spec.requires.to_vec())
        .unwrap_or_default();
    while let Some(required) = stack.pop() {
        if !visited.insert(required) {
            continue;
        }
        if let Some(spec) = package_spec(required) {
            stack.extend(spec.requires.iter().copied());
        }
    }
    visited
}

fn package_features_for_context(
    spec: &EnginePackageSpec,
    context: CargoFeatureContext,
) -> &'static [&'static str] {
    match context {
        CargoFeatureContext::Runtime => spec.runtime_features,
        CargoFeatureContext::Import => spec.import_features,
        CargoFeatureContext::Scripting => spec.scripting_features,
        CargoFeatureContext::ScriptingFfi => spec.scripting_ffi_features,
        CargoFeatureContext::Editor => spec.editor_features,
        CargoFeatureContext::EditorManifest => spec.editor_manifest_features,
        CargoFeatureContext::EditorRuntime => spec.editor_runtime_features,
        CargoFeatureContext::EditorShell => spec.editor_shell_features,
    }
}

fn editor_build_profile_contract_report(root: &Path) -> Result<EnginePackageContextReport, String> {
    let profile_root = editor_build_profile_root(root);
    let mut mismatches = Vec::new();
    let profiles = list_editor_build_profiles(&profile_root).map_err(|err| err.to_string())?;
    for profile in profiles {
        let plan = resolve_editor_build_plan(&profile_root, &profile.id)?;
        let expected_features = editor_cargo_features_for_packages(&plan.packages);
        let shell_features = generated_cargo_features_for_context(CargoFeatureContext::EditorShell)
            .into_iter()
            .map(|feature| feature.name)
            .collect::<BTreeSet<_>>();
        for feature in &expected_features {
            if !shell_features.contains(feature) {
                mismatches.push(format!(
                    "profile {} selects undeclared editor-shell feature {feature}",
                    profile.id
                ));
            }
        }
        if plan.manifest.enabled.as_slice() != plan.packages.enabled() {
            mismatches.push(format!(
                "profile {} manifest enabled package list does not match resolver output",
                profile.id
            ));
        }
        if plan.manifest.requested.as_slice() != plan.packages.requested() {
            mismatches.push(format!(
                "profile {} manifest requested package list does not match resolver output",
                profile.id
            ));
        }
        if plan.manifest.managed_defines != managed_engine_package_defines(&plan.packages) {
            mismatches.push(format!(
                "profile {} manifest managed defines do not match enabled packages",
                profile.id
            ));
        }
        if plan.manifest.catalog_hash != catalog_hash() {
            mismatches.push(format!(
                "profile {} manifest catalog hash does not match current catalog",
                profile.id
            ));
        }
    }

    for selection in [
        "acacia-ui",
        "acacia-render2d,acacia-ui",
        "acacia-render3d,acacia-animation",
        "acacia-video",
    ] {
        let plan = resolve_editor_build_plan(&profile_root, selection)?;
        if plan.manifest.managed_defines != managed_engine_package_defines(&plan.packages) {
            mismatches.push(format!(
                "custom selection {selection} managed defines do not match enabled packages"
            ));
        }
    }

    Ok(EnginePackageContextReport {
        name: "editor-build-profiles",
        manifest: profile_root,
        mismatches,
    })
}

fn managed_define_contract_report(root: &Path) -> Result<EnginePackageContextReport, String> {
    let mut mismatches = Vec::new();
    let full = resolve_editor_build_plan(&editor_build_profile_root(root), "full")?;
    let defines = full
        .manifest
        .managed_defines
        .split(';')
        .collect::<BTreeSet<_>>();
    if !defines.contains("ACACIA_ENGINE_PACKAGE_FILTERED") {
        mismatches.push("managed defines must include ACACIA_ENGINE_PACKAGE_FILTERED".to_string());
    }
    for package in full.packages.enabled() {
        let define = managed_engine_package_define(package);
        if !defines.contains(define.as_str()) {
            mismatches.push(format!("full profile is missing managed define {define}"));
        }
    }

    for path in [
        "crates/acacia-dev/src/main.rs",
        "crates/acacia-launcher/src/lib.rs",
        "crates/acacia-editor-shell/src/app.rs",
        "dotnet/Acacia/Engine/Acacia.Engine.csproj",
        "dotnet/Acacia/Editor/Acacia.Editor.csproj",
    ] {
        let full_path = root.join(path);
        let text = std::fs::read_to_string(&full_path)
            .map_err(|err| format!("read {}: {err}", full_path.display()))?;
        if !text.contains("AcaciaEnginePackageDefines")
            && !text.contains("managed_defines")
            && !text.contains("managedDefines")
            && !text.contains("EditorPackageBuildManifest")
        {
            mismatches.push(format!(
                "{path} is not wired to editor package managed defines"
            ));
        }
    }

    Ok(EnginePackageContextReport {
        name: "managed-defines",
        manifest: root.join("crates/acacia-dev/src/main.rs"),
        mismatches,
    })
}

fn engine_package_sync(args: Vec<String>) -> Result<(), String> {
    let options = EnginePackageSyncOptions::parse(args)?;
    if options.help {
        print_engine_package_sync_help();
        return Ok(());
    }

    let root = workspace_root()?;
    let reports = engine_package_sync_reports(&root, options.write)?;
    let ok = reports.iter().all(|report| report.mismatches.is_empty());

    if options.json {
        println!(
            "{}",
            json!({
                "ok": ok,
                "mode": if options.write { "write" } else { "check" },
                "contexts": reports.iter().map(|report| {
                    json!({
                        "name": report.name,
                        "manifest": report.manifest.display().to_string(),
                        "updated": report.updated,
                        "mismatches": report.mismatches,
                    })
                }).collect::<Vec<_>>(),
            })
        );
    } else {
        println!(
            "engine package feature sync: {}",
            if ok { "ok" } else { "drift" }
        );
        for report in &reports {
            let action = if report.updated { "updated" } else { "checked" };
            if report.mismatches.is_empty() {
                println!("  {}: {action}", report.name);
            } else {
                println!("  {}:", report.name);
                for mismatch in &report.mismatches {
                    println!("    - {mismatch}");
                }
            }
        }
    }

    if ok {
        Ok(())
    } else if options.write {
        Err("engine package feature sync wrote changes but drift remains".to_string())
    } else {
        Err("engine package feature drift detected; run engine-package-sync --write".to_string())
    }
}

fn print_engine_package_sync_help() {
    println!("acacia-dev engine-package-sync");
    println!();
    println!("  --check  verify managed Cargo feature arrays; default");
    println!("  --write  rewrite managed Cargo feature arrays from the package catalog");
    println!("  --json   output machine-readable report");
    println!("  --help   show this help");
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct EnginePackageSyncOptions {
    write: bool,
    json: bool,
    help: bool,
}

impl EnginePackageSyncOptions {
    fn parse(args: Vec<String>) -> Result<Self, String> {
        let mut options = Self::default();
        for arg in args {
            match arg.as_str() {
                "--check" => options.write = false,
                "--write" => options.write = true,
                "--json" => options.json = true,
                "help" | "-h" | "--help" => options.help = true,
                other => return Err(format!("unknown engine-package-sync option '{other}'")),
            }
        }
        Ok(options)
    }
}

fn engine_package_sync_reports(
    root: &Path,
    write: bool,
) -> Result<Vec<EnginePackageSyncReport>, String> {
    ENGINE_PACKAGE_FEATURE_CONTEXTS
        .iter()
        .map(|context| engine_package_sync_report(root, *context, write))
        .collect()
}

fn engine_package_sync_report(
    root: &Path,
    context: EnginePackageFeatureContext,
    write: bool,
) -> Result<EnginePackageSyncReport, String> {
    let manifest = root.join(context.manifest);
    let mut text = std::fs::read_to_string(&manifest)
        .map_err(|err| format!("read {}: {err}", manifest.display()))?;
    let mut updated = false;
    if write {
        updated = write_generated_cargo_features(&manifest, &text, context.context)?;
        if updated {
            text = std::fs::read_to_string(&manifest)
                .map_err(|err| format!("read {}: {err}", manifest.display()))?;
        }
    }

    let features = read_cargo_features_from_text(&manifest, &text)?;
    let mut mismatches = Vec::new();
    if let Some(expected_default) = generated_default_cargo_features_for_context(context.context) {
        match features.get("default") {
            Some(actual_default) => compare_feature_entries(
                "default",
                actual_default,
                &expected_default,
                &mut mismatches,
            ),
            None => mismatches.push("missing generated default feature".to_string()),
        }
    }
    for generated in generated_cargo_features_for_context(context.context) {
        match features.get(&generated.name) {
            Some(actual) => compare_feature_entries(
                &generated.name,
                actual,
                &generated.entries,
                &mut mismatches,
            ),
            None => mismatches.push(format!("missing generated feature {}", generated.name)),
        }
    }

    Ok(EnginePackageSyncReport {
        name: context.name,
        manifest,
        mismatches,
        updated,
    })
}

fn read_cargo_features_from_text(
    path: &Path,
    text: &str,
) -> Result<BTreeMap<String, Vec<String>>, String> {
    let manifest = text
        .parse::<toml::Value>()
        .map_err(|err| format!("parse {}: {err}", path.display()))?;
    let features = manifest
        .get("features")
        .and_then(toml::Value::as_table)
        .ok_or_else(|| format!("{} has no [features] table", path.display()))?;
    let mut parsed = BTreeMap::new();
    for (name, entries) in features {
        let entries = entries
            .as_array()
            .ok_or_else(|| format!("feature {name} in {} is not an array", path.display()))?
            .iter()
            .map(|entry| {
                entry.as_str().map(str::to_string).ok_or_else(|| {
                    format!(
                        "feature {name} in {} has a non-string entry",
                        path.display()
                    )
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        parsed.insert(name.clone(), entries);
    }
    Ok(parsed)
}

fn compare_feature_entries(
    feature: &str,
    actual: &[String],
    expected: &[String],
    mismatches: &mut Vec<String>,
) {
    let duplicates = duplicate_entries(actual);
    if !duplicates.is_empty() {
        mismatches.push(format!(
            "feature {feature} has duplicate entries: {}",
            duplicates.join(", ")
        ));
    }
    if actual == expected {
        return;
    }

    let actual_set = actual.iter().collect::<BTreeSet<_>>();
    let expected_set = expected.iter().collect::<BTreeSet<_>>();
    let missing = expected
        .iter()
        .filter(|entry| !actual_set.contains(entry))
        .cloned()
        .collect::<Vec<_>>();
    let extra = actual
        .iter()
        .filter(|entry| !expected_set.contains(entry))
        .cloned()
        .collect::<Vec<_>>();

    if missing.is_empty() && extra.is_empty() {
        mismatches.push(format!(
            "feature {feature} entries differ; expected [{}], got [{}]",
            expected.join(", "),
            actual.join(", ")
        ));
    } else {
        if !missing.is_empty() {
            mismatches.push(format!(
                "feature {feature} is missing entries: {}",
                missing.join(", ")
            ));
        }
        if !extra.is_empty() {
            mismatches.push(format!(
                "feature {feature} has unmanaged entries: {}",
                extra.join(", ")
            ));
        }
    }
}

fn duplicate_entries(entries: &[String]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut duplicates = BTreeSet::new();
    for entry in entries {
        if !seen.insert(entry.as_str()) {
            duplicates.insert(entry.clone());
        }
    }
    duplicates.into_iter().collect()
}

fn write_generated_cargo_features(
    manifest: &Path,
    text: &str,
    context: CargoFeatureContext,
) -> Result<bool, String> {
    let mut document = text
        .parse::<DocumentMut>()
        .map_err(|err| format!("parse {}: {err}", manifest.display()))?;
    if !document["features"].is_table() {
        document["features"] = Item::Table(Default::default());
    }
    let features = document["features"]
        .as_table_mut()
        .ok_or_else(|| format!("{} [features] is not a table", manifest.display()))?;
    if let Some(default_features) = generated_default_cargo_features_for_context(context) {
        features.insert("default", cargo_feature_array(&default_features));
    }
    for generated in generated_cargo_features_for_context(context) {
        features.insert(&generated.name, cargo_feature_array(&generated.entries));
    }

    let updated = document.to_string();
    if updated != text {
        std::fs::write(manifest, updated)
            .map_err(|err| format!("write {}: {err}", manifest.display()))?;
        Ok(true)
    } else {
        Ok(false)
    }
}

fn cargo_feature_array(entries: &[String]) -> Item {
    let mut array = Array::new();
    if entries.len() <= 1 {
        for entry in entries {
            array.push(entry.as_str());
        }
        return Item::Value(array.into());
    }

    array.set_trailing_comma(true);
    array.set_trailing("\n");
    for entry in entries {
        let mut value = TomlEditValue::from(entry.as_str());
        value.decor_mut().set_prefix("\n    ");
        array.push_formatted(value);
    }
    Item::Value(array.into())
}

fn editor_build_plan(args: Vec<String>) -> Result<(), String> {
    let options = EditorBuildPlanOptions::parse(args)?;
    if options.help {
        print_editor_build_plan_help();
        return Ok(());
    }

    let root = workspace_root()?;
    let profile_root = editor_build_profile_root(&root);
    let plan = resolve_editor_build_plan(&profile_root, &options.engine_packages)?;
    let cargo_features = editor_cargo_features_for_packages(&plan.packages);
    if let Some(path) = &options.manifest_out {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|err| format!("create {}: {err}", parent.display()))?;
        }
        let text = serde_json::to_string_pretty(&plan.manifest)
            .map_err(|err| format!("serialize editor package build manifest: {err}"))?;
        std::fs::write(path, text).map_err(|err| format!("write {}: {err}", path.display()))?;
    }

    match options.format {
        EditorBuildPlanFormat::Json => {
            println!(
                "{}",
                json!({
                    "source": plan.source,
                    "mode": plan.mode,
                    "profileName": plan.profile_name,
                    "manifestPath": options.manifest_out.as_ref().map(|path| path.display().to_string()),
                    "requested": plan.packages.requested(),
                    "enabled": plan.packages.enabled(),
                    "managedDefines": managed_engine_package_defines(&plan.packages),
                    "cargoFeatures": cargo_features,
                    "manifest": plan.manifest,
                })
            );
        }
        EditorBuildPlanFormat::Shell => {
            println!("source={}", plan.source);
            println!("mode={}", plan.mode);
            println!("profile_name={}", plan.profile_name.unwrap_or_default());
            println!(
                "manifest_path={}",
                options
                    .manifest_out
                    .as_ref()
                    .map(|path| path.display().to_string())
                    .unwrap_or_default()
            );
            println!(
                "managed_defines={}",
                managed_engine_package_defines(&plan.packages)
            );
            println!("requested={}", plan.packages.requested().join(","));
            println!("enabled={}", plan.packages.enabled().join(","));
            println!("cargo_features={}", cargo_features.join(","));
        }
    }
    Ok(())
}

fn print_editor_build_plan_help() {
    println!("acacia-dev editor-build-plan");
    println!();
    println!("  --engine-packages <profile|package-list>  editor profile id or comma-separated package ids");
    println!("  --manifest-out <path>                     write editor-package-build.json");
    println!("  --format json|shell                       output format; defaults to json");
    println!("  --json                                    alias for --format json");
    println!("  --shell                                   alias for --format shell");
    println!("  --help                                    show this help");
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct EditorBuildPlanOptions {
    engine_packages: String,
    manifest_out: Option<PathBuf>,
    format: EditorBuildPlanFormat,
    help: bool,
}

impl EditorBuildPlanOptions {
    fn parse(args: Vec<String>) -> Result<Self, String> {
        let mut options = Self {
            engine_packages: "full".to_string(),
            manifest_out: None,
            format: EditorBuildPlanFormat::Json,
            help: false,
        };
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            if let Some(value) = arg.strip_prefix("--engine-packages=") {
                options.engine_packages = non_empty_arg("--engine-packages", value)?;
            } else if arg == "--engine-packages" {
                let value = args
                    .next()
                    .ok_or_else(|| "--engine-packages requires a value".to_string())?;
                options.engine_packages = non_empty_arg("--engine-packages", &value)?;
            } else if let Some(value) = arg.strip_prefix("--manifest-out=") {
                options.manifest_out = Some(PathBuf::from(non_empty_arg("--manifest-out", value)?));
            } else if arg == "--manifest-out" {
                let value = args
                    .next()
                    .ok_or_else(|| "--manifest-out requires a value".to_string())?;
                options.manifest_out =
                    Some(PathBuf::from(non_empty_arg("--manifest-out", &value)?));
            } else if let Some(value) = arg.strip_prefix("--format=") {
                options.format = EditorBuildPlanFormat::parse(value)?;
            } else if arg == "--format" {
                let value = args
                    .next()
                    .ok_or_else(|| "--format requires a value".to_string())?;
                options.format = EditorBuildPlanFormat::parse(&value)?;
            } else if arg == "--json" {
                options.format = EditorBuildPlanFormat::Json;
            } else if arg == "--shell" {
                options.format = EditorBuildPlanFormat::Shell;
            } else if matches!(arg.as_str(), "help" | "-h" | "--help") {
                options.help = true;
            } else {
                return Err(format!("unknown editor-build-plan option '{arg}'"));
            }
        }
        Ok(options)
    }
}

fn non_empty_arg(name: &str, value: &str) -> Result<String, String> {
    let value = value.trim();
    if value.is_empty() {
        Err(format!("{name} requires a non-empty value"))
    } else {
        Ok(value.to_string())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum EditorBuildPlanFormat {
    Json,
    Shell,
}

impl EditorBuildPlanFormat {
    fn parse(value: &str) -> Result<Self, String> {
        match value {
            "json" => Ok(Self::Json),
            "shell" => Ok(Self::Shell),
            other => Err(format!("unknown editor-build-plan format '{other}'")),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct EditorBuildPlan {
    source: String,
    mode: String,
    profile_name: Option<String>,
    packages: ResolvedEnginePackages,
    manifest: EditorPackageBuildManifest,
}

fn resolve_editor_build_plan(
    profile_root: &Path,
    selection: &str,
) -> Result<EditorBuildPlan, String> {
    let selection = selection.trim();
    if selection.is_empty() {
        return Err("editor build package selection must not be empty".to_string());
    }

    let (source, mode, profile_name, packages) =
        if selection.contains(',') || package_spec(selection).is_some() {
            let requested = selection
                .split(',')
                .map(str::trim)
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>();
            if requested.is_empty() {
                return Err(
                    "custom editor package selection must name at least one package".to_string(),
                );
            }
            let packages =
                resolve_custom_editor_build_packages(requested).map_err(|err| err.to_string())?;
            ("custom".to_string(), "custom".to_string(), None, packages)
        } else {
            let resolved = resolve_editor_build_profile(profile_root, selection)
                .map_err(|err| err.to_string())?;
            (
                "profile".to_string(),
                resolved.profile.id,
                Some(resolved.profile.name),
                resolved.packages,
            )
        };

    let manifest = EditorPackageBuildManifest::new(mode.clone(), &packages);
    Ok(EditorBuildPlan {
        source,
        mode,
        profile_name,
        packages,
        manifest,
    })
}

fn check_bindgen() -> Result<(), String> {
    let root = workspace_root()?;
    let generated_root = root
        .join("target")
        .join("acacia-dev")
        .join(format!("bindgen-check-{}", std::process::id()));
    let rust_out = generated_root.join("bindings/output");
    let csharp_out = generated_root.join("dotnet/Acacia/Engine");
    let header_out = rust_out.join("acacia.h");
    let _ = std::fs::remove_dir_all(&generated_root);
    std::fs::create_dir_all(&rust_out)
        .map_err(|err| format!("create {}: {err}", rust_out.display()))?;
    std::fs::create_dir_all(&csharp_out)
        .map_err(|err| format!("create {}: {err}", csharp_out.display()))?;

    let status = Command::new("cargo")
        .current_dir(&root)
        .arg("run")
        .arg("-p")
        .arg("acacia-bindgen")
        .arg("--")
        .arg("--api-dir")
        .arg("crates/acacia-bindgen/api")
        .arg("--rust-out")
        .arg(&rust_out)
        .arg("--csharp-out")
        .arg(&csharp_out)
        .arg("--header-out")
        .arg(&header_out)
        .status()
        .map_err(|err| format!("run acacia-bindgen: {err}"))?;
    if !status.success() {
        let _ = std::fs::remove_dir_all(&generated_root);
        return Err(format!("acacia-bindgen failed with {status}"));
    }

    let mut drift = Vec::new();
    for name in [
        "layout_assertions.rs",
        "ffi_types.rs",
        "layout_hashes.rs",
        "managed_component_kinds.rs",
        "ffi_retain.rs",
        "acacia.h",
    ] {
        compare_generated_file(
            &root.join("bindings/output").join(name),
            &rust_out.join(name),
            &mut drift,
        )?;
    }
    for name in [
        "FfiTypes.g.cs",
        "NativeMethods.g.cs",
        "ManagedComponentKinds.g.cs",
    ] {
        compare_generated_file(
            &root.join("dotnet/Acacia/Engine").join(name),
            &csharp_out.join(name),
            &mut drift,
        )?;
    }
    let _ = std::fs::remove_dir_all(&generated_root);

    if drift.is_empty() {
        println!("generated bindings are current");
        Ok(())
    } else {
        Err(format!(
            "generated binding drift detected: {}",
            drift
                .iter()
                .map(|path: &PathBuf| path.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        ))
    }
}

fn compare_generated_file(
    committed: &Path,
    generated: &Path,
    drift: &mut Vec<PathBuf>,
) -> Result<(), String> {
    let committed_text = std::fs::read_to_string(committed)
        .map_err(|err| format!("read {}: {err}", committed.display()))?;
    let generated_text = std::fs::read_to_string(generated)
        .map_err(|err| format!("read {}: {err}", generated.display()))?;
    if committed_text != generated_text {
        drift.push(committed.to_path_buf());
    }
    Ok(())
}

fn actions(args: Vec<String>) -> Result<(), String> {
    let options = ActionOptions::parse(args)?;
    if options.help {
        print_actions_help();
    } else if options.json {
        println!("{}", actions_json());
    } else {
        print_actions(options.coverage);
    }
    Ok(())
}

fn print_actions_help() {
    println!("acacia-dev actions");
    println!();
    println!("  --coverage  include runnable/deferred/not-implemented coverage metadata");
    println!("  --json      emit machine-readable action inventory with coverage metadata");
    println!("  --help      show this help");
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct ActionOptions {
    coverage: bool,
    json: bool,
    help: bool,
}

impl ActionOptions {
    fn parse(args: Vec<String>) -> Result<Self, String> {
        let mut options = Self::default();
        for arg in args {
            match arg.as_str() {
                "--coverage" => options.coverage = true,
                "--json" => options.json = true,
                "help" | "-h" | "--help" => options.help = true,
                other => return Err(format!("unknown actions option '{other}'")),
            }
        }
        Ok(options)
    }
}

fn print_verify_help() {
    println!("Validation tiers:");
    for tier in VerifyTier::ALL {
        println!("  verify-{}:", tier.name());
        for step in tier.steps() {
            println!("    - {}", step.display());
        }
    }
}

fn print_tier_with_options(tier: VerifyTier, steps: &[Step], options: &VerifyOptions) {
    println!("verify-{}:", tier.name());
    for step in steps {
        println!(
            "  - {}",
            step.display_with_timeout(options.effective_timeout(step))
        );
    }
}

fn workspace_root() -> Result<PathBuf, String> {
    let mut dir = env::current_dir().map_err(|err| err.to_string())?;
    loop {
        let manifest = dir.join("Cargo.toml");
        if manifest.exists() {
            let text = std::fs::read_to_string(&manifest)
                .map_err(|err| format!("read {}: {err}", manifest.display()))?;
            if text.contains("[workspace]") {
                return Ok(dir);
            }
        }
        if !dir.pop() {
            return Err("could not find workspace Cargo.toml".to_string());
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum VerifyTier {
    Fast,
    Editor,
    Replay,
    UiDoc,
    Input,
    Viewport,
    Tilemap,
    CoreClr,
    Gpu,
    GpuRuntime,
    GpuReadback,
    GpuShell,
    UiLinux,
    UiMac,
    Dogfood,
    DogfoodRuntime,
    Release,
    BuildMatrix,
    DeviceSmoke,
    Mac,
    Linux,
    Android,
    AllAvailable,
    AllStrict,
}

impl VerifyTier {
    const ALL: &'static [Self] = &[
        Self::Fast,
        Self::Editor,
        Self::Replay,
        Self::UiDoc,
        Self::Input,
        Self::Viewport,
        Self::Tilemap,
        Self::CoreClr,
        Self::Gpu,
        Self::GpuRuntime,
        Self::GpuReadback,
        Self::GpuShell,
        Self::UiLinux,
        Self::UiMac,
        Self::Dogfood,
        Self::DogfoodRuntime,
        Self::Release,
        Self::BuildMatrix,
        Self::DeviceSmoke,
        Self::Mac,
        Self::Linux,
        Self::Android,
        Self::AllAvailable,
        Self::AllStrict,
    ];

    fn parse(value: &str) -> Result<Self, String> {
        match value.strip_prefix("verify-").unwrap_or(value) {
            "fast" => Ok(Self::Fast),
            "editor" => Ok(Self::Editor),
            "replay" | "session-replay" | "routes" | "route-schema" => Ok(Self::Replay),
            "ui-doc" | "ui-document" | "uidoc" | "css" => Ok(Self::UiDoc),
            "input" | "play-input" | "input-routes" => Ok(Self::Input),
            "viewport" | "viewport-model" | "canvas" => Ok(Self::Viewport),
            "tilemap" | "tilemaps" | "tiles" => Ok(Self::Tilemap),
            "coreclr" => Ok(Self::CoreClr),
            "gpu" => Ok(Self::Gpu),
            "gpu-runtime" | "runtime-gpu" => Ok(Self::GpuRuntime),
            "gpu-readback" | "readback-gpu" => Ok(Self::GpuReadback),
            "gpu-shell" | "shell-gpu" => Ok(Self::GpuShell),
            "ui-linux" | "linux-ui" | "ui" => Ok(Self::UiLinux),
            "ui-mac" | "mac-ui" | "ui-macos" | "macos-ui" => Ok(Self::UiMac),
            "dogfood" => Ok(Self::Dogfood),
            "dogfood-runtime" | "runtime-dogfood" | "chess-runtime" => Ok(Self::DogfoodRuntime),
            "release" => Ok(Self::Release),
            "build-matrix" | "platform-builds" | "player-builds" => Ok(Self::BuildMatrix),
            "device-smoke" | "sim-smoke" | "simulator-smoke" => Ok(Self::DeviceSmoke),
            "mac" | "macos" => Ok(Self::Mac),
            "linux" => Ok(Self::Linux),
            "android" => Ok(Self::Android),
            "all" | "all-available" => Ok(Self::AllAvailable),
            "all-strict" => Ok(Self::AllStrict),
            other => Err(format!(
                "unknown verify tier '{other}' (expected fast, editor, replay, ui-doc, input, viewport, tilemap, coreclr, gpu, gpu-runtime, gpu-readback, gpu-shell, ui-linux, ui-mac, dogfood, dogfood-runtime, release, build-matrix, device-smoke, mac, linux, android, all-available, all-strict, or all)"
            )),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Fast => "fast",
            Self::Editor => "editor",
            Self::Replay => "replay",
            Self::UiDoc => "ui-doc",
            Self::Input => "input",
            Self::Viewport => "viewport",
            Self::Tilemap => "tilemap",
            Self::CoreClr => "coreclr",
            Self::Gpu => "gpu",
            Self::GpuRuntime => "gpu-runtime",
            Self::GpuReadback => "gpu-readback",
            Self::GpuShell => "gpu-shell",
            Self::UiLinux => "ui-linux",
            Self::UiMac => "ui-mac",
            Self::Dogfood => "dogfood",
            Self::DogfoodRuntime => "dogfood-runtime",
            Self::Release => "release",
            Self::BuildMatrix => "build-matrix",
            Self::DeviceSmoke => "device-smoke",
            Self::Mac => "mac",
            Self::Linux => "linux",
            Self::Android => "android",
            Self::AllAvailable => "all-available",
            Self::AllStrict => "all-strict",
        }
    }

    fn steps(self) -> Vec<Step> {
        match self {
            Self::Fast => fast_steps(),
            Self::Editor => editor_steps(),
            Self::Replay => replay_steps(),
            Self::UiDoc => ui_doc_steps(),
            Self::Input => input_steps(),
            Self::Viewport => viewport_steps(),
            Self::Tilemap => tilemap_steps(),
            Self::CoreClr => coreclr_steps(),
            Self::Gpu => gpu_steps(),
            Self::GpuRuntime => gpu_runtime_steps(),
            Self::GpuReadback => gpu_readback_steps(),
            Self::GpuShell => gpu_shell_steps(),
            Self::UiLinux => ui_linux_steps(),
            Self::UiMac => ui_mac_steps(),
            Self::Dogfood => dogfood_steps(),
            Self::DogfoodRuntime => dogfood_runtime_steps(),
            Self::Release => release_steps(),
            Self::BuildMatrix => build_matrix_steps(),
            Self::DeviceSmoke => device_smoke_steps(),
            Self::Mac => mac_steps(),
            Self::Linux => linux_steps(),
            Self::Android => android_steps(),
            Self::AllAvailable | Self::AllStrict => all_steps(),
        }
    }

    fn allows_unavailable(self) -> bool {
        matches!(self, Self::AllAvailable)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct VerifyOptions {
    tier: VerifyTier,
    list: bool,
    dry_run: bool,
    keep_going: bool,
    json: bool,
    actions: bool,
    help: bool,
    only: Vec<String>,
    skip: Vec<String>,
    timeout_override: Option<Duration>,
    log_dir: Option<PathBuf>,
}

impl Default for VerifyOptions {
    fn default() -> Self {
        Self {
            tier: VerifyTier::Fast,
            list: false,
            dry_run: false,
            keep_going: false,
            json: false,
            actions: false,
            help: false,
            only: Vec::new(),
            skip: Vec::new(),
            timeout_override: None,
            log_dir: None,
        }
    }
}

impl VerifyOptions {
    fn parse(args: Vec<String>) -> Result<Self, String> {
        let mut options = Self::default();
        let mut index = 0;
        while index < args.len() {
            let arg = &args[index];
            match arg.as_str() {
                "--list" => options.list = true,
                "--dry-run" => options.dry_run = true,
                "--keep-going" => options.keep_going = true,
                "--json" => options.json = true,
                "--actions" => options.actions = true,
                "help" | "-h" | "--help" => options.help = true,
                "--only" => {
                    index += 1;
                    let value = args
                        .get(index)
                        .ok_or_else(|| "--only requires a step-name substring".to_string())?;
                    options.only.push(value.to_string());
                }
                "--skip" => {
                    index += 1;
                    let value = args
                        .get(index)
                        .ok_or_else(|| "--skip requires a step-name substring".to_string())?;
                    options.skip.push(value.to_string());
                }
                "--timeout" => {
                    index += 1;
                    let value = args
                        .get(index)
                        .ok_or_else(|| "--timeout requires seconds".to_string())?;
                    options.timeout_override = Some(parse_timeout(value)?);
                }
                "--log-dir" => {
                    index += 1;
                    let value = args
                        .get(index)
                        .ok_or_else(|| "--log-dir requires a path".to_string())?;
                    options.log_dir = Some(PathBuf::from(value));
                }
                value if value.starts_with("--only=") => {
                    options.only.push(value["--only=".len()..].to_string());
                }
                value if value.starts_with("--skip=") => {
                    options.skip.push(value["--skip=".len()..].to_string());
                }
                value if value.starts_with("--timeout=") => {
                    options.timeout_override = Some(parse_timeout(&value["--timeout=".len()..])?);
                }
                value if value.starts_with("--log-dir=") => {
                    options.log_dir = Some(PathBuf::from(&value["--log-dir=".len()..]));
                }
                value if !value.starts_with('-') => options.tier = VerifyTier::parse(value)?,
                other => return Err(format!("unknown verify option '{other}'")),
            }
            index += 1;
        }
        Ok(options)
    }

    fn effective_timeout(&self, step: &Step) -> Duration {
        self.timeout_override.unwrap_or(step.timeout)
    }
}

fn parse_timeout(value: &str) -> Result<Duration, String> {
    let seconds = value
        .parse::<u64>()
        .map_err(|err| format!("invalid timeout {value:?}: {err}"))?;
    if seconds == 0 {
        return Err("timeout must be at least 1 second".to_string());
    }
    Ok(Duration::from_secs(seconds))
}

fn filter_steps(steps: Vec<Step>, only: &[String], skip: &[String]) -> Result<Vec<Step>, String> {
    let steps = steps
        .into_iter()
        .filter(|step| only.is_empty() || only.iter().any(|filter| step_matches(step, filter)))
        .filter(|step| !skip.iter().any(|filter| step_matches(step, filter)))
        .collect::<Vec<_>>();
    if steps.is_empty() {
        return Err("verify step filters selected no steps".to_string());
    }
    Ok(steps)
}

fn step_matches(step: &Step, filter: &str) -> bool {
    let filter = filter.to_ascii_lowercase();
    step.name.to_ascii_lowercase().contains(&filter)
        || step.program.to_ascii_lowercase().contains(&filter)
        || step
            .args
            .iter()
            .any(|arg| arg.to_ascii_lowercase().contains(&filter))
}

fn default_log_dir(root: &Path, tier: VerifyTier) -> PathBuf {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default();
    root.join("target").join("acacia-dev").join(format!(
        "verify-{}-{timestamp}-{}",
        tier.name(),
        std::process::id()
    ))
}

fn verify_plan_json(tier: VerifyTier, steps: &[Step], options: &VerifyOptions) -> Value {
    json!({
        "tier": tier.name(),
        "mode": if options.dry_run { "dry-run" } else if options.list { "list" } else { "run" },
        "keepGoing": options.keep_going,
        "only": &options.only,
        "skip": &options.skip,
        "steps": steps.iter().map(|step| {
            json!({
                "name": step.name,
                "command": step.command_words(),
                "display": step.display_with_timeout(options.effective_timeout(step)),
                "timeoutSeconds": options.effective_timeout(step).as_secs(),
                "requires": step.required_environment(),
            })
        }).collect::<Vec<_>>(),
    })
}

struct VerifySummary {
    tier: VerifyTier,
    duration: Duration,
    log_dir: PathBuf,
    reports: Vec<StepReport>,
}

impl VerifySummary {
    fn passed(&self) -> bool {
        self.reports
            .iter()
            .all(|report| !report.outcome.blocks_success(self.tier))
    }

    fn failure_message(&self) -> String {
        let failures = self
            .reports
            .iter()
            .filter(|report| report.outcome.blocks_success(self.tier))
            .map(|report| format!("{} {}", report.name, report.outcome.label()))
            .collect::<Vec<_>>();
        format!(
            "verify-{} failed after {:.1?}: {}",
            self.tier.name(),
            self.duration,
            failures.join(", ")
        )
    }

    fn to_json(&self) -> Value {
        json!({
            "tier": self.tier.name(),
            "passed": self.passed(),
            "durationMs": self.duration.as_millis(),
            "logDir": self.log_dir.display().to_string(),
            "steps": self.reports.iter().map(StepReport::to_json).collect::<Vec<_>>(),
        })
    }
}

fn print_step_report(report: &StepReport) {
    match &report.outcome {
        StepOutcome::Passed => println!("passed in {:.1?}", report.duration),
        StepOutcome::Unavailable(message) => println!("unavailable: {message}"),
        StepOutcome::Failed(reason) => println!("failed: {reason}"),
        StepOutcome::TimedOut(timeout) => println!("timeout after {}s", timeout.as_secs()),
    }
    if let Some(path) = &report.stdout_log {
        println!("stdout log: {}", path.display());
    }
    if let Some(path) = &report.stderr_log {
        println!("stderr log: {}", path.display());
    }
}

fn print_summary(summary: &VerifySummary) {
    println!();
    println!("logs: {}", summary.log_dir.display());
    println!("summary:");
    for report in &summary.reports {
        println!(
            "  - {}: {} ({:.1?})",
            report.name,
            report.outcome.label(),
            report.duration
        );
    }
    if summary.passed() {
        println!(
            "verify-{} passed in {:.1?}",
            summary.tier.name(),
            summary.duration
        );
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum StepKind {
    Command,
    UiSessionRequired(UiPlatform),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum UiPlatform {
    LinuxKde,
    MacOs,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Step {
    name: &'static str,
    program: &'static str,
    args: Vec<&'static str>,
    env: Vec<(&'static str, &'static str)>,
    kind: StepKind,
    timeout: Duration,
}

impl Step {
    fn command(name: &'static str, program: &'static str, args: Vec<&'static str>) -> Self {
        Self {
            name,
            program,
            args,
            env: Vec::new(),
            kind: StepKind::Command,
            timeout: Duration::from_secs(120),
        }
    }

    fn ui(
        name: &'static str,
        platform: UiPlatform,
        program: &'static str,
        args: Vec<&'static str>,
    ) -> Self {
        Self {
            name,
            program,
            args,
            env: Vec::new(),
            kind: StepKind::UiSessionRequired(platform),
            timeout: Duration::from_secs(120),
        }
    }

    fn with_env(mut self, key: &'static str, value: &'static str) -> Self {
        self.env.push((key, value));
        self
    }

    fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    fn display(&self) -> String {
        self.display_with_timeout(self.timeout)
    }

    fn display_with_timeout(&self, timeout: Duration) -> String {
        let env = self
            .env
            .iter()
            .map(|(key, value)| format!("{key}={value} "))
            .collect::<String>();
        let marker = match self.kind {
            StepKind::Command => "",
            StepKind::UiSessionRequired(UiPlatform::LinuxKde) => "[requires-linux-kde-gui] ",
            StepKind::UiSessionRequired(UiPlatform::MacOs) => "[requires-macos-gui] ",
        };
        format!(
            "{marker}timeout={}s {}{} {}",
            timeout.as_secs(),
            env,
            self.program,
            self.args.join(" ")
        )
    }

    fn command_words(&self) -> Vec<String> {
        let mut words = Vec::new();
        for (key, value) in &self.env {
            words.push(format!("{key}={value}"));
        }
        words.push(self.program.to_string());
        words.extend(self.args.iter().map(|arg| (*arg).to_string()));
        words
    }

    fn required_environment(&self) -> &'static str {
        match self.kind {
            StepKind::Command => "headless",
            StepKind::UiSessionRequired(UiPlatform::LinuxKde) => "linux-kde-gui",
            StepKind::UiSessionRequired(UiPlatform::MacOs) => "macos-gui",
        }
    }

    fn run(&self, root: &Path, config: &StepRunConfig<'_>) -> Result<StepReport, String> {
        let started = Instant::now();
        if let StepKind::UiSessionRequired(platform) = self.kind {
            if let Some(message) = ui_session_unavailable(platform) {
                return Ok(StepReport {
                    name: self.name.to_string(),
                    command: self.command_words(),
                    duration: started.elapsed(),
                    outcome: StepOutcome::Unavailable(message),
                    stdout_log: None,
                    stderr_log: None,
                });
            }
        }
        let log_paths = config
            .log_dir
            .map(|log_dir| step_log_paths(log_dir, config.index, self.name));
        let mut command = Command::new(self.program);
        command.current_dir(root);
        command.args(self.args.iter().map(OsStr::new));
        for (key, value) in &self.env {
            command.env(key, value);
        }
        if let Some((stdout_log, stderr_log)) = &log_paths {
            let stdout = File::create(stdout_log)
                .map_err(|err| format!("create stdout log {}: {err}", stdout_log.display()))?;
            let stderr = File::create(stderr_log)
                .map_err(|err| format!("create stderr log {}: {err}", stderr_log.display()))?;
            command.stdout(Stdio::from(stdout));
            command.stderr(Stdio::from(stderr));
        }
        let mut child = command.spawn().map_err(|err| {
            format!(
                "failed to start '{}': {err} ({})",
                self.name,
                self.display_with_timeout(config.timeout)
            )
        })?;
        let status = match child
            .wait_timeout(config.timeout)
            .map_err(|err| format!("failed while waiting for '{}': {err}", self.name))?
        {
            Some(status) => status,
            None => {
                let _ = child.kill();
                let _ = child.wait();
                return Ok(StepReport {
                    name: self.name.to_string(),
                    command: self.command_words(),
                    duration: started.elapsed(),
                    outcome: StepOutcome::TimedOut(config.timeout),
                    stdout_log: log_paths.as_ref().map(|(stdout, _)| stdout.clone()),
                    stderr_log: log_paths.as_ref().map(|(_, stderr)| stderr.clone()),
                });
            }
        };
        let outcome = if status.success() {
            StepOutcome::Passed
        } else {
            StepOutcome::Failed(exit_status_label(status))
        };
        Ok(StepReport {
            name: self.name.to_string(),
            command: self.command_words(),
            duration: started.elapsed(),
            outcome,
            stdout_log: log_paths.as_ref().map(|(stdout, _)| stdout.clone()),
            stderr_log: log_paths.as_ref().map(|(_, stderr)| stderr.clone()),
        })
    }
}

struct StepRunConfig<'a> {
    index: usize,
    timeout: Duration,
    log_dir: Option<&'a Path>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct StepReport {
    name: String,
    command: Vec<String>,
    duration: Duration,
    outcome: StepOutcome,
    stdout_log: Option<PathBuf>,
    stderr_log: Option<PathBuf>,
}

impl StepReport {
    fn to_json(&self) -> Value {
        json!({
            "name": &self.name,
            "command": &self.command,
            "status": self.outcome.label(),
            "detail": self.outcome.detail(),
            "durationMs": self.duration.as_millis(),
            "stdoutLog": self.stdout_log.as_ref().map(|path| path.display().to_string()),
            "stderrLog": self.stderr_log.as_ref().map(|path| path.display().to_string()),
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum StepOutcome {
    Passed,
    Failed(String),
    TimedOut(Duration),
    Unavailable(String),
}

impl StepOutcome {
    fn label(&self) -> &'static str {
        match self {
            Self::Passed => "passed",
            Self::Failed(_) => "failed",
            Self::TimedOut(_) => "timed-out",
            Self::Unavailable(_) => "unavailable",
        }
    }

    fn detail(&self) -> Option<String> {
        match self {
            Self::Passed => None,
            Self::Failed(reason) | Self::Unavailable(reason) => Some(reason.clone()),
            Self::TimedOut(timeout) => Some(format!("timeout after {}s", timeout.as_secs())),
        }
    }

    fn blocks_success(&self, tier: VerifyTier) -> bool {
        match self {
            Self::Passed => false,
            Self::Unavailable(_) if tier.allows_unavailable() => false,
            Self::Unavailable(_) | Self::Failed(_) | Self::TimedOut(_) => true,
        }
    }
}

fn step_log_paths(log_dir: &Path, index: usize, name: &str) -> (PathBuf, PathBuf) {
    let slug = step_slug(name);
    (
        log_dir.join(format!("{:02}-{slug}.stdout.log", index + 1)),
        log_dir.join(format!("{:02}-{slug}.stderr.log", index + 1)),
    )
}

fn step_slug(name: &str) -> String {
    let mut slug = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    slug.trim_matches('-').to_string()
}

fn exit_status_label(status: std::process::ExitStatus) -> String {
    if let Some(code) = status.code() {
        return format!("exit status {code}");
    }
    #[cfg(unix)]
    if let Some(signal) = status.signal() {
        return format!("terminated by signal {signal}");
    }
    "process failed without an exit code".to_string()
}

fn ui_session_unavailable(platform: UiPlatform) -> Option<String> {
    match platform {
        UiPlatform::LinuxKde => linux_kde_session_unavailable(),
        UiPlatform::MacOs => macos_gui_session_unavailable(),
    }
}

fn linux_kde_session_unavailable() -> Option<String> {
    if !cfg!(target_os = "linux") {
        return Some(format!(
            "Linux UI validation is not implemented for {}",
            env::consts::OS
        ));
    }

    let display = os_env("DISPLAY");
    let wayland = os_env("WAYLAND_DISPLAY");
    let runtime = os_env("XDG_RUNTIME_DIR");
    let desktop = string_env("XDG_CURRENT_DESKTOP");
    let session_type = string_env("XDG_SESSION_TYPE");
    linux_kde_session_unavailable_from(
        display.as_deref(),
        wayland.as_deref(),
        runtime.as_deref(),
        desktop.as_deref(),
        session_type.as_deref(),
    )
}

fn linux_kde_session_unavailable_from(
    display: Option<&OsStr>,
    wayland: Option<&OsStr>,
    runtime: Option<&OsStr>,
    desktop: Option<&str>,
    session_type: Option<&str>,
) -> Option<String> {
    if display.is_none() && wayland.is_none() {
        return Some("no DISPLAY or WAYLAND_DISPLAY in this session".to_string());
    }
    if runtime.is_none() {
        return Some("no XDG_RUNTIME_DIR for the user session bus".to_string());
    }
    let desktop = desktop.unwrap_or_default();
    if !desktop.to_ascii_lowercase().contains("kde") {
        return Some(format!(
            "XDG_CURRENT_DESKTOP is {desktop:?}, expected KDE/Plasma for strict UI validation"
        ));
    }
    if wayland.is_some()
        && !matches!(session_type, Some(value) if value.eq_ignore_ascii_case("wayland"))
    {
        return Some(format!(
            "WAYLAND_DISPLAY is set but XDG_SESSION_TYPE is {:?}, expected wayland for KDE Wayland validation",
            session_type.unwrap_or("")
        ));
    }
    None
}

fn macos_gui_session_unavailable() -> Option<String> {
    if !cfg!(target_os = "macos") {
        return Some(format!(
            "macOS UI validation is not implemented for {}",
            env::consts::OS
        ));
    }

    let ssh_connection = string_env("SSH_CONNECTION");
    let home = os_env("HOME");
    let tmpdir = os_env("TMPDIR");
    let cf_user_text_encoding = os_env("__CF_USER_TEXT_ENCODING");
    macos_gui_session_unavailable_from(
        ssh_connection.as_deref(),
        home.as_deref(),
        tmpdir.as_deref(),
        cf_user_text_encoding.as_deref(),
    )
}

fn macos_gui_session_unavailable_from(
    ssh_connection: Option<&str>,
    home: Option<&OsStr>,
    tmpdir: Option<&OsStr>,
    cf_user_text_encoding: Option<&OsStr>,
) -> Option<String> {
    if home.is_none() {
        return Some("HOME is not set for the macOS GUI user".to_string());
    }
    if tmpdir.is_none() {
        return Some("TMPDIR is not set for the macOS GUI user".to_string());
    }
    if cf_user_text_encoding.is_none() {
        if ssh_connection.is_some() {
            return Some(
                "SSH_CONNECTION is set and __CF_USER_TEXT_ENCODING is missing; the logged-in macOS GUI session is not visible"
                    .to_string(),
            );
        }
        return Some(
            "__CF_USER_TEXT_ENCODING is missing; AppKit-style GUI session is not visible"
                .to_string(),
        );
    }
    None
}

fn os_env(key: &str) -> Option<std::ffi::OsString> {
    env::var_os(key).filter(|value| !value.is_empty())
}

fn string_env(key: &str) -> Option<String> {
    env::var(key).ok().filter(|value| !value.is_empty())
}

fn headless_validation_steps() -> Vec<Step> {
    let mut steps = fast_steps();
    steps.extend(editor_steps());
    steps.extend(replay_steps());
    steps.extend(ui_doc_steps());
    steps.extend(input_steps());
    steps.extend(viewport_steps());
    steps.extend(tilemap_steps());
    steps.extend(coreclr_steps());
    steps.extend(gpu_steps());
    steps.extend(dogfood_steps());
    steps.extend(dogfood_runtime_steps());
    dedup_steps(steps)
}

fn all_steps() -> Vec<Step> {
    let mut steps = headless_validation_steps();
    steps.extend(ui_linux_steps());
    steps.extend(ui_mac_steps());
    steps.extend(release_steps());
    steps.extend(build_matrix_steps());
    steps.extend(device_smoke_steps());
    dedup_steps(steps)
}

fn mac_steps() -> Vec<Step> {
    let mut steps = headless_validation_steps();
    steps.extend(ui_mac_steps());
    dedup_steps(steps)
}

fn linux_steps() -> Vec<Step> {
    let mut steps = headless_validation_steps();
    steps.extend(ui_linux_steps());
    dedup_steps(steps)
}

fn android_steps() -> Vec<Step> {
    headless_validation_steps()
}

fn fast_steps() -> Vec<Step> {
    vec![
        Step::command("rustfmt check", "cargo", vec!["fmt", "--check"])
            .with_timeout(Duration::from_secs(120)),
        Step::command(
            "editor baseline clippy",
            "cargo",
            vec![
                "clippy",
                "--no-deps",
                "-p",
                "acacia-dev",
                "-p",
                "acacia-cli",
                "-p",
                "acacia-editor",
                "-p",
                "acacia-editor-runtime",
                "-p",
                "acacia-editor-mcp",
                "--all-targets",
            ],
        )
        .with_timeout(Duration::from_secs(600)),
        Step::command(
            "dev runner unit tests",
            "cargo",
            vec!["test", "-p", "acacia-dev"],
        )
        .with_timeout(Duration::from_secs(90)),
        Step::command(
            "editor crate unit and integration tests",
            "cargo",
            vec!["test", "-p", "acacia-editor"],
        )
        .with_timeout(Duration::from_secs(240)),
        Step::command(
            "editor runtime ordinary tests",
            "cargo",
            vec!["test", "-p", "acacia-editor-runtime"],
        )
        .with_timeout(Duration::from_secs(240)),
        Step::command(
            "editor shell unit tests",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-editor-shell",
                "--bin",
                "acacia-editor-shell",
            ],
        )
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "editor CLI session tests",
            "cargo",
            vec!["test", "-p", "acacia-cli", "editor::"],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "MCP protocol tests",
            "cargo",
            vec!["test", "-p", "acacia-editor-mcp"],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "C# Engine tests",
            "dotnet",
            vec![
                "test",
                "dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj",
                "--nologo",
            ],
        )
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "C# Editor tests",
            "dotnet",
            vec![
                "test",
                "dotnet/Acacia/Editor/Tests/Acacia.Editor.Tests.csproj",
                "--nologo",
            ],
        )
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "C# FieldScanner tests",
            "dotnet",
            vec![
                "test",
                "dotnet/Acacia/FieldScanner/Tests/ScannerTests.csproj",
                "--nologo",
            ],
        )
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "generated FFI binding consistency",
            "cargo",
            vec!["run", "-p", "acacia-dev", "--", "check-bindgen"],
        )
        .with_timeout(Duration::from_secs(300)),
    ]
}

fn editor_steps() -> Vec<Step> {
    vec![
        Step::command(
            "editor workflow tests",
            "cargo",
            vec!["test", "-p", "acacia-editor", "--test", "workflows"],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "editor UX snapshot tests",
            "cargo",
            vec!["test", "-p", "acacia-editor", "--test", "ux_snapshots"],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "editor CLI session tests",
            "cargo",
            vec!["test", "-p", "acacia-cli", "editor::"],
        )
        .with_timeout(Duration::from_secs(180)),
    ]
}

fn replay_steps() -> Vec<Step> {
    vec![
        Step::command(
            "editor protocol replay unit tests",
            "cargo",
            vec!["test", "-p", "acacia-editor", "protocol::tests::"],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "editor route schema contract tests",
            "cargo",
            vec!["test", "-p", "acacia-editor", "route_descriptor_contract"],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "editor route inventory and replay UX snapshot",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-editor",
                "--test",
                "ux_snapshots",
                "route_schema_and_session_replay",
            ],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "editor CLI replay tests",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-cli",
                "editor::session_log_records_replayable_requests_and_responses",
            ],
        )
        .with_timeout(Duration::from_secs(180)),
    ]
}

fn ui_doc_steps() -> Vec<Step> {
    vec![Step::command(
        "UI document style and linked CSS UX snapshot",
        "cargo",
        vec![
            "test",
            "-p",
            "acacia-editor",
            "--test",
            "ux_snapshots",
            "ui_document_style",
        ],
    )
    .with_timeout(Duration::from_secs(180))]
}

fn input_steps() -> Vec<Step> {
    vec![
        Step::command(
            "editor input route UX snapshot",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-editor",
                "--test",
                "ux_snapshots",
                "input_route",
            ],
        )
        .with_timeout(Duration::from_secs(180)),
        coreclr_no_run_step("CoreCLR input injection compile", "input_injection"),
    ]
}

fn viewport_steps() -> Vec<Step> {
    vec![
        Step::command(
            "UI canvas viewport pointer mapping",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-ui",
                "scaled_overlay_pointer_maps_viewport_position_to_canvas_layout",
            ],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "editor shell viewport reload model",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-editor-shell",
                "--test",
                "viewport_render",
                "reload_world_does_not_accumulate_entities",
            ],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "editor shell viewport command surface",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-editor-shell",
                "--test",
                "viewport_render",
                "execute_command_runs_builtins_on_preview_world",
            ],
        )
        .with_timeout(Duration::from_secs(180)),
    ]
}

fn tilemap_steps() -> Vec<Step> {
    vec![
        Step::command(
            "tilemap visible range tests",
            "cargo",
            vec!["test", "-p", "acacia-tilemap", "visible_range"],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "tilemap frame prep tests",
            "cargo",
            vec!["test", "-p", "acacia-tilemap", "frame_prep"],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "tilemap isometric picking tests",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-tilemap",
                "isometric_cell_from_local_picks_the_containing_diamond",
            ],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "tilemap end-to-end viewport tests",
            "cargo",
            vec!["test", "-p", "acacia-tilemap", "--test", "end_to_end"],
        )
        .with_timeout(Duration::from_secs(240)),
        Step::command(
            "tilemap collision integration tests",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-tilemap",
                "--test",
                "collision_integration",
            ],
        )
        .with_timeout(Duration::from_secs(240)),
        Step::command(
            "tilemap shader parse tests",
            "cargo",
            vec!["test", "-p", "acacia-tilemap", "--test", "shader_parse"],
        )
        .with_timeout(Duration::from_secs(180)),
    ]
}

fn coreclr_steps() -> Vec<Step> {
    let mut steps = coreclr_no_run_steps();
    steps.extend([
        isolated_coreclr_step(
            "CoreCLR scripted play",
            "scripted_play",
            "coreclr_script_executes_and_mutates_transform",
        ),
        isolated_coreclr_step(
            "CoreCLR input injection",
            "input_injection",
            "injected_keys_reach_a_script_via_the_keyboard_api",
        ),
    ]);
    steps
}

fn coreclr_no_run_steps() -> Vec<Step> {
    vec![
        coreclr_no_run_step("CoreCLR scripted play compile", "scripted_play"),
        coreclr_no_run_step("CoreCLR input injection compile", "input_injection"),
    ]
}

fn coreclr_no_run_step(name: &'static str, test_file: &'static str) -> Step {
    Step::command(
        name,
        "cargo",
        vec![
            "test",
            "-p",
            "acacia-editor-runtime",
            "--test",
            test_file,
            "--no-run",
        ],
    )
    .with_timeout(Duration::from_secs(180))
}

fn isolated_coreclr_step(
    name: &'static str,
    test_file: &'static str,
    test_name: &'static str,
) -> Step {
    Step::command(
        name,
        "cargo",
        vec![
            "test",
            "-p",
            "acacia-editor-runtime",
            "--test",
            test_file,
            test_name,
            "--",
            "--ignored",
            "--exact",
            "--test-threads=1",
        ],
    )
    .with_env("RUST_TEST_THREADS", "1")
    .with_env("ACACIA_VERIFY_STRICT_CORECLR", "1")
    .with_timeout(Duration::from_secs(300))
}

fn gpu_steps() -> Vec<Step> {
    let mut steps = gpu_runtime_steps();
    steps.extend(gpu_readback_steps());
    steps.extend(gpu_shell_steps());
    steps
}

fn gpu_runtime_steps() -> Vec<Step> {
    vec![Step::command(
        "runtime offscreen render tests",
        "cargo",
        vec![
            "test",
            "-p",
            "acacia-editor-runtime",
            "--test",
            "render_frame",
            "--",
            "--ignored",
        ],
    )
    .with_timeout(Duration::from_secs(240))]
}

fn gpu_readback_steps() -> Vec<Step> {
    vec![Step::command(
        "GPU readback tests",
        "cargo",
        vec!["test", "-p", "acacia-gpu", "--test", "texture_readback"],
    )
    .with_timeout(Duration::from_secs(180))]
}

fn gpu_shell_steps() -> Vec<Step> {
    vec![Step::command(
        "shell viewport model tests",
        "cargo",
        vec![
            "test",
            "-p",
            "acacia-editor-shell",
            "--test",
            "viewport_render",
        ],
    )
    .with_timeout(Duration::from_secs(240))]
}

fn ui_linux_steps() -> Vec<Step> {
    vec![
        Step::ui(
            "Linux KDE GUI preflight",
            UiPlatform::LinuxKde,
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-dev",
                "tests::linux_ui_preflight",
                "--",
                "--ignored",
                "--exact",
            ],
        )
        .with_timeout(Duration::from_secs(60)),
        Step::ui(
            "Linux KDE viewport render readback",
            UiPlatform::LinuxKde,
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-editor-shell",
                "--test",
                "viewport_render",
                "reload_world_preserves_editor_camera",
                "--",
                "--exact",
                "--test-threads=1",
            ],
        )
        .with_env("RUST_TEST_THREADS", "1")
        .with_timeout(Duration::from_secs(240)),
        Step::ui(
            "Linux KDE viewport resize readback",
            UiPlatform::LinuxKde,
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-editor-shell",
                "--test",
                "viewport_render",
                "resize_changes_readback_dimensions",
                "--",
                "--exact",
                "--test-threads=1",
            ],
        )
        .with_env("RUST_TEST_THREADS", "1")
        .with_timeout(Duration::from_secs(240)),
    ]
}

fn ui_mac_steps() -> Vec<Step> {
    vec![
        Step::ui(
            "macOS GUI preflight",
            UiPlatform::MacOs,
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-dev",
                "tests::mac_ui_preflight",
                "--",
                "--ignored",
                "--exact",
            ],
        )
        .with_timeout(Duration::from_secs(60)),
        Step::ui(
            "macOS native editor window automation",
            UiPlatform::MacOs,
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-dev",
                "tests::mac_ui_native_editor_smoke",
                "--",
                "--ignored",
                "--exact",
                "--test-threads=1",
            ],
        )
        .with_env("RUST_TEST_THREADS", "1")
        .with_timeout(Duration::from_secs(900)),
        Step::ui(
            "macOS viewport render readback",
            UiPlatform::MacOs,
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-editor-shell",
                "--test",
                "viewport_render",
                "reload_world_preserves_editor_camera",
                "--",
                "--exact",
                "--test-threads=1",
            ],
        )
        .with_env("RUST_TEST_THREADS", "1")
        .with_timeout(Duration::from_secs(240)),
        Step::ui(
            "macOS viewport resize readback",
            UiPlatform::MacOs,
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-editor-shell",
                "--test",
                "viewport_render",
                "resize_changes_readback_dimensions",
                "--",
                "--exact",
                "--test-threads=1",
            ],
        )
        .with_env("RUST_TEST_THREADS", "1")
        .with_timeout(Duration::from_secs(240)),
    ]
}

fn dogfood_steps() -> Vec<Step> {
    Vec::new()
}

fn dogfood_runtime_steps() -> Vec<Step> {
    vec![
        coreclr_no_run_step("CoreCLR runtime API probe compile", "runtime_api_probe"),
        isolated_coreclr_step(
            "CoreCLR runtime API probe",
            "runtime_api_probe",
            "runtime_window_input_and_asset_server_apis",
        ),
    ]
}

fn release_steps() -> Vec<Step> {
    vec![
        Step::command(
            "build target and profile contract tests",
            "cargo",
            vec!["test", "-p", "acacia-cli", "platform::"],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "desktop bundle contract tests",
            "cargo",
            vec!["test", "-p", "acacia-cli", "bundle::test_bundle_"],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "editor build route streaming tests",
            "cargo",
            vec!["test", "-p", "acacia-editor", "run_streaming_command"],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "release CLI build",
            "cargo",
            vec!["build", "-p", "acacia-cli", "--release"],
        )
        .with_timeout(Duration::from_secs(600)),
        Step::command(
            "release editor shell build",
            "cargo",
            vec!["build", "-p", "acacia-editor-shell", "--release"],
        )
        .with_timeout(Duration::from_secs(600)),
    ]
}

fn build_matrix_steps() -> Vec<Step> {
    Vec::new()
}

fn device_smoke_steps() -> Vec<Step> {
    Vec::new()
}

fn dedup_steps(steps: Vec<Step>) -> Vec<Step> {
    let mut unique = Vec::new();
    for step in steps {
        if !unique.iter().any(|seen| seen == &step) {
            unique.push(step);
        }
    }
    unique
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CaseKind {
    Success,
    Failure,
    UndoRedo,
    State,
    Replay,
    Artifact,
    Unavailable,
}

#[derive(Clone, Copy, Debug)]
struct ActionSpec {
    category: &'static str,
    action: &'static str,
    cases: &'static [CaseKind],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CoverageStatus {
    Covered,
    Deferred,
    NotImplemented,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct ActionCoverage {
    status: CoverageStatus,
    tiers: &'static [&'static str],
    detail: &'static str,
}

const TIERS_NONE: &[&str] = &[];
const TIERS_EDITOR: &[&str] = &["editor"];
const TIERS_EDITOR_REPLAY: &[&str] = &["editor", "replay"];
const TIERS_EDITOR_CORECLR_DOGFOOD_RUNTIME: &[&str] = &["editor", "coreclr", "dogfood-runtime"];
const TIERS_UI_DOC_EDITOR: &[&str] = &["ui-doc", "editor"];
const TIERS_INPUT_CORECLR: &[&str] = &["input", "coreclr"];
const TIERS_VIEWPORT: &[&str] = &["viewport"];
const TIERS_VIEWPORT_GPU_SHELL: &[&str] = &["viewport", "gpu-shell"];
const TIERS_TILEMAP: &[&str] = &["tilemap"];
const TIERS_REPLAY: &[&str] = &["replay"];
const TIERS_CORECLR_DOGFOOD_RUNTIME: &[&str] = &["coreclr", "dogfood-runtime"];
const TIERS_GPU_RUNTIME: &[&str] = &["gpu-runtime"];
const TIERS_RELEASE: &[&str] = &["release"];
const TIERS_BUILD_MATRIX: &[&str] = &["build-matrix"];
const TIERS_DEVICE_SMOKE: &[&str] = &["device-smoke"];
const TIERS_UI_LINUX: &[&str] = &["ui-linux"];
const TIERS_UI_MAC: &[&str] = &["ui-mac"];
const TIERS_NATIVE_UI: &[&str] = &["ui-linux", "ui-mac"];
const TIERS_DOGFOOD: &[&str] = &["dogfood"];
const TIERS_DOGFOOD_RUNTIME: &[&str] = &["dogfood-runtime"];
const UNMAPPED_COVERAGE_DETAIL: &str =
    "No local verifier mapping has been recorded for this action.";

const ACTIONS: &[ActionSpec] = &[
    action(
        "project",
        "create project",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "project",
        "reject invalid project path/name",
        &[CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "project",
        "open existing project",
        &[CaseKind::Success, CaseKind::State],
    ),
    action(
        "project",
        "open missing or invalid project",
        &[CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "project",
        "register recent project",
        &[CaseKind::Success, CaseKind::State],
    ),
    action(
        "project",
        "remove recent project",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "project",
        "save all",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "project",
        "dirty state transitions",
        &[CaseKind::Success, CaseKind::State, CaseKind::UndoRedo],
    ),
    action("world", "new world", &[CaseKind::Success, CaseKind::State]),
    action(
        "world",
        "open world",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "world",
        "save world",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "world",
        "save world as",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "world",
        "close world",
        &[CaseKind::Success, CaseKind::State],
    ),
    action(
        "world",
        "reject path traversal",
        &[CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "world",
        "reload after save",
        &[CaseKind::Success, CaseKind::State],
    ),
    action(
        "hierarchy",
        "create 3D node",
        &[CaseKind::Success, CaseKind::State, CaseKind::UndoRedo],
    ),
    action(
        "hierarchy",
        "create 2D node",
        &[CaseKind::Success, CaseKind::State, CaseKind::UndoRedo],
    ),
    action(
        "hierarchy",
        "create general node",
        &[CaseKind::Success, CaseKind::State, CaseKind::UndoRedo],
    ),
    action(
        "hierarchy",
        "reject mixed-dimension parenting",
        &[CaseKind::Failure, CaseKind::State],
    ),
    action(
        "hierarchy",
        "rename node",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "hierarchy",
        "duplicate node",
        &[CaseKind::Success, CaseKind::State, CaseKind::UndoRedo],
    ),
    action(
        "hierarchy",
        "delete node",
        &[CaseKind::Success, CaseKind::State, CaseKind::UndoRedo],
    ),
    action(
        "hierarchy",
        "reparent node",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "hierarchy",
        "reorder node",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "hierarchy",
        "enable or disable node",
        &[CaseKind::Success, CaseKind::State, CaseKind::UndoRedo],
    ),
    action(
        "hierarchy",
        "multi-select and clear selection",
        &[CaseKind::Success, CaseKind::State],
    ),
    action(
        "hierarchy",
        "find node by name",
        &[CaseKind::Success, CaseKind::Failure],
    ),
    action(
        "transform",
        "get transform",
        &[CaseKind::Success, CaseKind::Failure],
    ),
    action(
        "transform",
        "set 3D transform",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "transform",
        "set 2D transform through route",
        &[CaseKind::Success, CaseKind::State, CaseKind::UndoRedo],
    ),
    action(
        "transform",
        "reject transform on general node",
        &[CaseKind::Failure, CaseKind::State],
    ),
    action(
        "transform",
        "reject malformed transform",
        &[CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "inspector",
        "list attachable components",
        &[CaseKind::Success, CaseKind::State],
    ),
    action(
        "inspector",
        "attach component",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "inspector",
        "remove component",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "inspector",
        "reject unknown or dimension-mismatched component",
        &[CaseKind::Failure, CaseKind::State],
    ),
    action(
        "inspector",
        "set primitive field",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "inspector",
        "set enum field",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "inspector",
        "set bool field",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "inspector",
        "set vector color or reference field",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "inspector",
        "clear reference",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "inspector",
        "edit array field",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "inspector",
        "reset and revert component properties",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "scripts",
        "create script",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "scripts",
        "build scripts",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "scripts",
        "attach or detach script",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "scripts",
        "set script field",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "scripts",
        "reload scripts with lock and pending states",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "scripts",
        "contain script exceptions",
        &[CaseKind::Failure, CaseKind::Artifact, CaseKind::State],
    ),
    action(
        "assets",
        "refresh assets",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "assets",
        "create or delete folder",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "assets",
        "reject asset path traversal",
        &[CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "assets",
        "import or reimport asset",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "assets",
        "create primitive mesh material data asset UI document animation clip",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "assets",
        "rename move or delete asset",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "assets",
        "search labels dependencies and preview metadata",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "ui-document",
        "prepare authoring IDs",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "ui-document",
        "insert panel label and button templates",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "ui-document",
        "reject duplicate missing IDs and malformed HTML",
        &[CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "ui-document",
        "set element field",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "ui-document",
        "set linked stylesheet selector or declaration field",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "ui-document",
        "set element CSS property across inline embedded and linked sources",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "ui-document",
        "reject non-local non-CSS or missing stylesheet href",
        &[CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "ui-document",
        "reject missing element unsupported field and invalid CSS property",
        &[CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "ui-document",
        "undo and redo markup stylesheet and style-property edits",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::UndoRedo],
    ),
    action(
        "console-jobs",
        "get clear pause collapse and clear-on-play console",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "console-jobs",
        "execute known and unknown console commands",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "console-jobs",
        "enqueue and run jobs",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "play",
        "enter pause step and exit play",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "play",
        "read play state snapshot",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "play",
        "send command keyboard and pointer input",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "play",
        "reject keyboard input without a runtime backend",
        &[CaseKind::Failure, CaseKind::State],
    ),
    action(
        "play",
        "reject malformed keyboard key lists",
        &[CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "play",
        "reject pointer input without coordinates or with malformed buttons",
        &[CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "play",
        "deliver pointer coordinates and buttons to a runtime backend",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "play",
        "render frame",
        &[
            CaseKind::Success,
            CaseKind::Failure,
            CaseKind::Unavailable,
            CaseKind::Artifact,
        ],
    ),
    action(
        "play",
        "preserve authored render components in play overlay",
        &[CaseKind::Success, CaseKind::State],
    ),
    action(
        "viewport",
        "map scaled overlay pointer coordinates into canvas layout space",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "viewport",
        "reload preview world without accumulating stale entities",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "viewport",
        "run preview console commands against the viewport world",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "viewport",
        "verify GPU readback and resize in a real desktop session",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Unavailable],
    ),
    action(
        "tilemap",
        "compute orthogonal visible ranges for inside boundary and outside viewports",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "tilemap",
        "compute isometric visible ranges against brute-force intersection",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "tilemap",
        "pick the containing isometric diamond from local coordinates",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "tilemap",
        "prepare partial viewport draw data and cull off-viewport maps",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "tilemap",
        "generate and update collision geometry from tile definitions",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "tilemap",
        "parse tilemap shaders and reject shader contract drift",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "build",
        "build scripts",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "build",
        "build Linux player",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "build",
        "build macOS player",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "build",
        "reject invalid target or profile",
        &[CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "device-smoke",
        "launch Android build once on a device or emulator",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Unavailable],
    ),
    action(
        "device-smoke",
        "launch iOS simulator build once",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Unavailable],
    ),
    action(
        "session-replay",
        "list and describe routes",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "session-replay",
        "dispatch malformed JSON and bad route requests",
        &[CaseKind::Failure, CaseKind::Replay],
    ),
    action(
        "session-replay",
        "persist mutations across session lines",
        &[CaseKind::Success, CaseKind::Replay, CaseKind::State],
    ),
    action(
        "session-replay",
        "record and replay session logs",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Replay],
    ),
    action(
        "session-replay",
        "enforce max steps payload and project-root bounds",
        &[CaseKind::Failure, CaseKind::Replay, CaseKind::Artifact],
    ),
    action(
        "linux-ui",
        "detect KDE graphical session",
        &[CaseKind::Success, CaseKind::Unavailable, CaseKind::Artifact],
    ),
    action(
        "linux-ui",
        "reject SSH-only session without DISPLAY or WAYLAND_DISPLAY",
        &[CaseKind::Unavailable, CaseKind::Artifact],
    ),
    action(
        "linux-ui",
        "reject missing XDG_RUNTIME_DIR session bus",
        &[CaseKind::Unavailable, CaseKind::Artifact],
    ),
    action(
        "linux-ui",
        "reject non-KDE desktop for strict KDE coverage",
        &[CaseKind::Unavailable, CaseKind::Artifact],
    ),
    action(
        "linux-ui",
        "reject inconsistent KDE Wayland session variables",
        &[CaseKind::Unavailable, CaseKind::Artifact],
    ),
    action(
        "linux-ui",
        "verify GPU adapter and viewport render readback",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Unavailable],
    ),
    action(
        "linux-ui",
        "verify viewport resize readback",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Unavailable],
    ),
    action(
        "linux-ui",
        "drive KDE window focus keyboard pointer canvas hit testing and text input",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Unavailable],
    ),
    action(
        "linux-ui",
        "inspect UI document style controls and linked CSS edits in KDE",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Unavailable],
    ),
    action(
        "linux-ui",
        "select tilemap cells and verify viewport overlays in KDE",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Unavailable],
    ),
    action(
        "linux-ui",
        "launch editor shell and detect window",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "linux-ui",
        "dump accessibility tree",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "linux-ui",
        "assert core panels and controls visible",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "linux-ui",
        "drive project dialog node selection rename inspector panel switching and play controls",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "mac-ui",
        "detect logged-in macOS GUI session",
        &[CaseKind::Success, CaseKind::Unavailable, CaseKind::Artifact],
    ),
    action(
        "mac-ui",
        "reject SSH-only session without logged-in GUI access",
        &[CaseKind::Unavailable, CaseKind::Artifact],
    ),
    action(
        "mac-ui",
        "reject missing AppKit environment",
        &[CaseKind::Unavailable, CaseKind::Artifact],
    ),
    action(
        "mac-ui",
        "verify Metal adapter and viewport render readback",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Unavailable],
    ),
    action(
        "mac-ui",
        "verify viewport resize readback",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Unavailable],
    ),
    action(
        "mac-ui",
        "drive native focus keyboard pointer canvas hit testing and text input",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Unavailable],
    ),
    action(
        "mac-ui",
        "inspect UI document style controls and linked CSS edits on macOS",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Unavailable],
    ),
    action(
        "mac-ui",
        "select tilemap cells and verify viewport overlays on macOS",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Unavailable],
    ),
    action(
        "mac-ui",
        "launch editor shell and detect native window",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "mac-ui",
        "assert menu event loop focus keyboard and pointer delivery",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "dogfood",
        "open dogfood project",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "dogfood",
        "build scripts and enter play",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "dogfood-runtime",
        "compile dogfood chess runtime tests in a separate process",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "dogfood-runtime",
        "drive legal chess moves through the command channel",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Replay],
    ),
    action(
        "dogfood-runtime",
        "reject illegal chess moves through the command channel",
        &[CaseKind::Failure, CaseKind::Replay, CaseKind::State],
    ),
    action(
        "dogfood-runtime",
        "exercise runtime asset server window keyboard and mouse APIs from scripts",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::Artifact],
    ),
    action(
        "dogfood",
        "send legal and illegal input",
        &[CaseKind::Success, CaseKind::Failure, CaseKind::State],
    ),
    action(
        "dogfood",
        "step read save load and build Linux and macOS artifacts",
        &[
            CaseKind::Success,
            CaseKind::Failure,
            CaseKind::Replay,
            CaseKind::Artifact,
        ],
    ),
    action(
        "dogfood",
        "reject missing startup node file missing asset and broken script variants",
        &[CaseKind::Failure, CaseKind::Replay, CaseKind::Artifact],
    ),
];

const fn action(
    category: &'static str,
    action: &'static str,
    cases: &'static [CaseKind],
) -> ActionSpec {
    ActionSpec {
        category,
        action,
        cases,
    }
}

fn covered(tiers: &'static [&'static str], detail: &'static str) -> ActionCoverage {
    ActionCoverage {
        status: CoverageStatus::Covered,
        tiers,
        detail,
    }
}

fn deferred(tiers: &'static [&'static str], detail: &'static str) -> ActionCoverage {
    ActionCoverage {
        status: CoverageStatus::Deferred,
        tiers,
        detail,
    }
}

fn not_implemented(detail: &'static str) -> ActionCoverage {
    ActionCoverage {
        status: CoverageStatus::NotImplemented,
        tiers: TIERS_NONE,
        detail,
    }
}

fn action_coverage(spec: &ActionSpec) -> ActionCoverage {
    match spec.category {
        "project" => covered(
            TIERS_EDITOR_REPLAY,
            "Headless editor workflow and CLI session tests cover project lifecycle, validation errors, state changes, and replayable request artifacts.",
        ),
        "world" => covered(
            TIERS_EDITOR,
            "Headless editor workflow tests cover world creation, open/save/close behavior, reload, and path validation.",
        ),
        "hierarchy" => covered(
            TIERS_EDITOR,
            "Headless editor workflow tests cover hierarchy mutation, selection, validation failures, and undo/redo behavior.",
        ),
        "transform" => covered(
            TIERS_EDITOR,
            "Headless editor workflow tests cover transform reads/writes, dimension rules, malformed payloads, and undo/redo behavior.",
        ),
        "inspector" => covered(
            TIERS_EDITOR,
            "Headless editor workflow tests cover component attach/remove, field editing, reference handling, validation, and undo/redo behavior.",
        ),
        "scripts" => covered(
            TIERS_EDITOR_CORECLR_DOGFOOD_RUNTIME,
            "Editor workflow tests cover script authoring routes; CoreCLR and dogfood-runtime tiers cover build/play execution paths.",
        ),
        "assets" => covered(
            TIERS_EDITOR,
            "Editor workflow tests cover asset registry state, folder and file mutations, traversal rejection, metadata, and committed scaffold asset checks.",
        ),
        "ui-document" => covered(
            TIERS_UI_DOC_EDITOR,
            "The ui-doc tier and editor workflow tests cover authoring IDs, markup/style mutations, linked CSS validation, and undo/redo behavior.",
        ),
        "console-jobs" => covered(
            TIERS_EDITOR,
            "Headless editor workflow tests cover console state, command dispatch, job queue transitions, and failure artifacts.",
        ),
        "play" => play_action_coverage(spec.action),
        "viewport" => viewport_action_coverage(spec.action),
        "tilemap" => covered(
            TIERS_TILEMAP,
            "The tilemap tier covers visible ranges, isometric picking, viewport draw prep, collision geometry, and shader contract parsing.",
        ),
        "build" => build_action_coverage(spec.action),
        "session-replay" => covered(
            TIERS_REPLAY,
            "The replay tier covers route inventory, malformed requests, persisted session lines, recorded replay, and payload/root bounds.",
        ),
        "linux-ui" => linux_ui_action_coverage(spec.action),
        "mac-ui" => mac_ui_action_coverage(spec.action),
        "device-smoke" => device_smoke_action_coverage(spec.action),
        "dogfood" => dogfood_action_coverage(spec.action),
        "dogfood-runtime" => dogfood_runtime_action_coverage(spec.action),
        _ => not_implemented(UNMAPPED_COVERAGE_DETAIL),
    }
}

fn play_action_coverage(action: &str) -> ActionCoverage {
    match action {
        "enter pause step and exit play" | "read play state snapshot" => covered(
            TIERS_INPUT_CORECLR,
            "Input and CoreCLR tiers cover headless play state changes and snapshot reads.",
        ),
        "send command keyboard and pointer input"
        | "reject keyboard input without a runtime backend"
        | "reject malformed keyboard key lists"
        | "reject pointer input without coordinates or with malformed buttons"
        | "deliver pointer coordinates and buttons to a runtime backend" => covered(
            TIERS_INPUT_CORECLR,
            "The input tier validates keyboard and pointer routes; CoreCLR input injection proves keyboard state reaches scripts.",
        ),
        "render frame" | "preserve authored render components in play overlay" => covered(
            TIERS_GPU_RUNTIME,
            "The gpu-runtime tier renders frames offscreen, reads back image artifacts, and preserves UI overlay rendering without a native window.",
        ),
        _ => not_implemented(UNMAPPED_COVERAGE_DETAIL),
    }
}

fn viewport_action_coverage(action: &str) -> ActionCoverage {
    match action {
        "map scaled overlay pointer coordinates into canvas layout space" => covered(
            TIERS_VIEWPORT,
            "The viewport tier covers scaled overlay pointer mapping through the UI canvas layout tests.",
        ),
        "reload preview world without accumulating stale entities"
        | "run preview console commands against the viewport world" => covered(
            TIERS_VIEWPORT_GPU_SHELL,
            "The viewport and gpu-shell tiers cover headless viewport world reloads and command execution against the preview world.",
        ),
        "verify GPU readback and resize in a real desktop session" => deferred(
            TIERS_NATIVE_UI,
            "Headless GPU readback and shell viewport tests are wired, but proving a live GPU-backed editor window is deferred to real KDE/macOS GUI sessions.",
        ),
        _ => not_implemented(UNMAPPED_COVERAGE_DETAIL),
    }
}

fn build_action_coverage(action: &str) -> ActionCoverage {
    match action {
        "build scripts" => covered(
            TIERS_CORECLR_DOGFOOD_RUNTIME,
            "CoreCLR and dogfood-runtime tiers compile scripts and run isolated script-backed play tests.",
        ),
        "reject invalid target or profile" => covered(
            TIERS_RELEASE,
            "The release tier runs target/profile contract tests before release builds.",
        ),
        "build Linux player" | "build macOS player" => deferred(
            TIERS_BUILD_MATRIX,
            "The sample-backed player artifact builds were removed with the samples tree; restore this with a scaffold-backed dogfood project before marking it covered.",
        ),
        _ => not_implemented(UNMAPPED_COVERAGE_DETAIL),
    }
}

fn device_smoke_action_coverage(action: &str) -> ActionCoverage {
    match action {
        "launch Android build once on a device or emulator"
        | "launch iOS simulator build once" => deferred(
            TIERS_DEVICE_SMOKE,
            "The sample-backed device smoke launches were removed with the samples tree; restore this with a scaffold-backed dogfood project before marking it covered.",
        ),
        _ => not_implemented(UNMAPPED_COVERAGE_DETAIL),
    }
}

fn linux_ui_action_coverage(action: &str) -> ActionCoverage {
    match action {
        "detect KDE graphical session"
        | "reject SSH-only session without DISPLAY or WAYLAND_DISPLAY"
        | "reject missing XDG_RUNTIME_DIR session bus"
        | "reject non-KDE desktop for strict KDE coverage"
        | "reject inconsistent KDE Wayland session variables" => deferred(
            TIERS_UI_LINUX,
            "The ui-linux tier has explicit KDE preflight probes, but successful native evidence is deferred until a real KDE GUI session is available.",
        ),
        "verify GPU adapter and viewport render readback"
        | "verify viewport resize readback" => deferred(
            TIERS_UI_LINUX,
            "The ui-linux tier is wired to gated viewport readback checks; live KDE swapchain/window evidence is still deferred to a real KDE desktop.",
        ),
        "drive KDE window focus keyboard pointer canvas hit testing and text input"
        | "inspect UI document style controls and linked CSS edits in KDE"
        | "select tilemap cells and verify viewport overlays in KDE"
        | "launch editor shell and detect window"
        | "dump accessibility tree"
        | "assert core panels and controls visible"
        | "drive project dialog node selection rename inspector panel switching and play controls" => deferred(
            TIERS_UI_LINUX,
            "No committed native KDE automation driver exists yet; this must be completed from a real KDE desktop session.",
        ),
        _ => not_implemented(UNMAPPED_COVERAGE_DETAIL),
    }
}

fn mac_ui_action_coverage(action: &str) -> ActionCoverage {
    match action {
        "detect logged-in macOS GUI session"
        | "reject SSH-only session without logged-in GUI access"
        | "reject missing AppKit environment" => covered(
            TIERS_UI_MAC,
            "The ui-mac tier has explicit GUI preflight probes for logged-in AppKit-capable macOS sessions and SSH-only/missing-environment rejection.",
        ),
        "verify Metal adapter and viewport render readback"
        | "verify viewport resize readback" => covered(
            TIERS_UI_MAC,
            "The ui-mac tier runs gated macOS viewport readback and resize checks on a logged-in macOS GUI host.",
        ),
        "drive native focus keyboard pointer canvas hit testing and text input"
        | "launch editor shell and detect native window"
        | "assert menu event loop focus keyboard and pointer delivery" => covered(
            TIERS_UI_MAC,
            "The ui-mac tier builds the editor .app bundle, launches a real macOS window with a live control socket, validates focus/menu/accessibility/screenshot/file-dialog lifecycle through System Events, and drives native mouse/key events into the Game View with runtime input readback.",
        ),
        "inspect UI document style controls and linked CSS edits on macOS"
        | "select tilemap cells and verify viewport overlays on macOS" => deferred(
            TIERS_UI_MAC,
            "The ui-mac tier now validates the real app window and native input loop, but explicit native UI document editing and tilemap cell workflows are still deferred.",
        ),
        _ => not_implemented(UNMAPPED_COVERAGE_DETAIL),
    }
}

fn dogfood_action_coverage(action: &str) -> ActionCoverage {
    match action {
        "open dogfood project" => deferred(
            TIERS_DOGFOOD,
            "The dogfood tier has no dedicated dogfood project after removing the old samples; use samples/scaffold-project or a future dogfood project before marking this covered.",
        ),
        "build scripts and enter play"
        | "send legal and illegal input"
        | "reject missing startup node file missing asset and broken script variants" => deferred(
            TIERS_DOGFOOD,
            "The sample-backed dogfood project was removed; replace this with scaffold-backed project coverage before marking it covered.",
        ),
        "step read save load and build Linux and macOS artifacts" => deferred(
            TIERS_DOGFOOD,
            "The sample-backed dogfood project and player artifact builds were removed; restore via scaffold-backed dogfood coverage before marking it covered.",
        ),
        _ => not_implemented(UNMAPPED_COVERAGE_DETAIL),
    }
}

fn dogfood_runtime_action_coverage(action: &str) -> ActionCoverage {
    match action {
        "compile dogfood chess runtime tests in a separate process"
        | "drive legal chess moves through the command channel"
        | "reject illegal chess moves through the command channel" => deferred(
            TIERS_DOGFOOD_RUNTIME,
            "The sample-backed chess runtime test was removed; replace it with scaffold-backed dogfood runtime coverage before marking it covered.",
        ),
        "exercise runtime asset server window keyboard and mouse APIs from scripts" => covered(
            TIERS_DOGFOOD_RUNTIME,
            "The dogfood-runtime tier compiles and runs an isolated CoreCLR probe against samples/scaffold-project for script-visible asset-server diagnostics, window metadata, keyboard state, and pointer state.",
        ),
        _ => not_implemented(UNMAPPED_COVERAGE_DETAIL),
    }
}

fn actions_json() -> Value {
    json!({
        "actions": ACTIONS.iter().map(action_json).collect::<Vec<_>>(),
    })
}

fn action_json(spec: &ActionSpec) -> Value {
    let coverage = action_coverage(spec);
    json!({
        "category": spec.category,
        "action": spec.action,
        "cases": spec.cases.iter().map(|case| case.label()).collect::<Vec<_>>(),
        "coverage": {
            "status": coverage.status.label(),
            "tiers": coverage.tiers.to_vec(),
            "detail": coverage.detail,
        },
    })
}

fn print_actions(show_coverage: bool) {
    let mut current = "";
    for spec in ACTIONS {
        if spec.category != current {
            current = spec.category;
            println!("{current}:");
        }
        let cases = spec
            .cases
            .iter()
            .map(|case| case.label())
            .collect::<Vec<_>>()
            .join(", ");
        println!("  - {} [{}]", spec.action, cases);
        if show_coverage {
            let coverage = action_coverage(spec);
            println!(
                "    coverage: {} via {}",
                coverage.status.label(),
                tier_list(coverage.tiers)
            );
            println!("    detail: {}", coverage.detail);
        }
    }
}

impl CaseKind {
    fn label(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Failure => "failure",
            Self::UndoRedo => "undo-redo",
            Self::State => "state",
            Self::Replay => "replay",
            Self::Artifact => "artifact",
            Self::Unavailable => "unavailable",
        }
    }

    #[cfg(test)]
    fn is_non_happy_path(self) -> bool {
        !matches!(self, Self::Success)
    }
}

impl CoverageStatus {
    fn label(self) -> &'static str {
        match self {
            Self::Covered => "covered",
            Self::Deferred => "deferred",
            Self::NotImplemented => "not-implemented",
        }
    }
}

fn tier_list(tiers: &[&str]) -> String {
    if tiers.is_empty() {
        "none".to_string()
    } else {
        tiers.join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_verify_tiers() {
        assert_eq!(VerifyTier::parse("fast").unwrap(), VerifyTier::Fast);
        assert_eq!(VerifyTier::parse("replay").unwrap(), VerifyTier::Replay);
        assert_eq!(
            VerifyTier::parse("route-schema").unwrap(),
            VerifyTier::Replay
        );
        assert_eq!(VerifyTier::parse("ui-doc").unwrap(), VerifyTier::UiDoc);
        assert_eq!(VerifyTier::parse("ui-document").unwrap(), VerifyTier::UiDoc);
        assert_eq!(VerifyTier::parse("input").unwrap(), VerifyTier::Input);
        assert_eq!(VerifyTier::parse("play-input").unwrap(), VerifyTier::Input);
        assert_eq!(VerifyTier::parse("viewport").unwrap(), VerifyTier::Viewport);
        assert_eq!(VerifyTier::parse("canvas").unwrap(), VerifyTier::Viewport);
        assert_eq!(VerifyTier::parse("tilemap").unwrap(), VerifyTier::Tilemap);
        assert_eq!(
            VerifyTier::parse("gpu-runtime").unwrap(),
            VerifyTier::GpuRuntime
        );
        assert_eq!(
            VerifyTier::parse("readback-gpu").unwrap(),
            VerifyTier::GpuReadback
        );
        assert_eq!(
            VerifyTier::parse("shell-gpu").unwrap(),
            VerifyTier::GpuShell
        );
        assert_eq!(
            VerifyTier::parse("verify-ui-linux").unwrap(),
            VerifyTier::UiLinux
        );
        assert_eq!(VerifyTier::parse("linux-ui").unwrap(), VerifyTier::UiLinux);
        assert_eq!(VerifyTier::parse("ui-mac").unwrap(), VerifyTier::UiMac);
        assert_eq!(VerifyTier::parse("macos-ui").unwrap(), VerifyTier::UiMac);
        assert_eq!(VerifyTier::parse("dogfood").unwrap(), VerifyTier::Dogfood);
        assert_eq!(
            VerifyTier::parse("dogfood-runtime").unwrap(),
            VerifyTier::DogfoodRuntime
        );
        assert_eq!(
            VerifyTier::parse("chess-runtime").unwrap(),
            VerifyTier::DogfoodRuntime
        );
        assert_eq!(
            VerifyTier::parse("build-matrix").unwrap(),
            VerifyTier::BuildMatrix
        );
        assert_eq!(
            VerifyTier::parse("player-builds").unwrap(),
            VerifyTier::BuildMatrix
        );
        assert_eq!(
            VerifyTier::parse("device-smoke").unwrap(),
            VerifyTier::DeviceSmoke
        );
        assert_eq!(
            VerifyTier::parse("sim-smoke").unwrap(),
            VerifyTier::DeviceSmoke
        );
        assert_eq!(VerifyTier::parse("macos").unwrap(), VerifyTier::Mac);
        assert_eq!(VerifyTier::parse("linux").unwrap(), VerifyTier::Linux);
        assert_eq!(VerifyTier::parse("android").unwrap(), VerifyTier::Android);
        assert_eq!(VerifyTier::parse("all").unwrap(), VerifyTier::AllAvailable);
        assert_eq!(
            VerifyTier::parse("all-available").unwrap(),
            VerifyTier::AllAvailable
        );
        assert_eq!(
            VerifyTier::parse("all-strict").unwrap(),
            VerifyTier::AllStrict
        );
    }

    #[test]
    fn parses_verify_runner_options() {
        let options = VerifyOptions::parse(vec![
            "editor".into(),
            "--json".into(),
            "--keep-going".into(),
            "--only".into(),
            "snapshot".into(),
            "--skip=slow".into(),
            "--timeout=7".into(),
            "--log-dir".into(),
            "target/custom-logs".into(),
        ])
        .unwrap();

        assert_eq!(options.tier, VerifyTier::Editor);
        assert!(options.json);
        assert!(options.keep_going);
        assert_eq!(options.only, vec!["snapshot"]);
        assert_eq!(options.skip, vec!["slow"]);
        assert_eq!(options.timeout_override, Some(Duration::from_secs(7)));
        assert_eq!(options.log_dir, Some(PathBuf::from("target/custom-logs")));
    }

    #[test]
    fn rejects_bad_verify_runner_options() {
        assert!(VerifyOptions::parse(vec!["--timeout=0".into()]).is_err());
        assert!(VerifyOptions::parse(vec!["--timeout".into()]).is_err());
        assert!(VerifyOptions::parse(vec!["--only".into()]).is_err());
        assert!(VerifyOptions::parse(vec!["--log-dir".into()]).is_err());
    }

    #[test]
    fn parses_editor_build_plan_options() {
        let options = EditorBuildPlanOptions::parse(vec![
            "--engine-packages=2d".into(),
            "--manifest-out".into(),
            "target/editor-package-build.json".into(),
            "--shell".into(),
        ])
        .unwrap();

        assert_eq!(options.engine_packages, "2d");
        assert_eq!(
            options.manifest_out,
            Some(PathBuf::from("target/editor-package-build.json"))
        );
        assert_eq!(options.format, EditorBuildPlanFormat::Shell);
    }

    #[test]
    fn parses_engine_package_sync_options() {
        let check = EnginePackageSyncOptions::parse(vec!["--check".into()]).unwrap();
        assert!(!check.write);
        assert!(!check.json);

        let write =
            EnginePackageSyncOptions::parse(vec!["--write".into(), "--json".into()]).unwrap();
        assert!(write.write);
        assert!(write.json);
        assert!(EnginePackageSyncOptions::parse(vec!["--bogus".into()]).is_err());
    }

    #[test]
    fn editor_build_plan_resolves_named_toml_profile() {
        let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let profile_root = editor_build_profile_root(&workspace);

        let plan = resolve_editor_build_plan(&profile_root, "2d").unwrap();

        assert_eq!(plan.source, "profile");
        assert_eq!(plan.mode, "2d");
        assert_eq!(plan.profile_name, Some("2D Editor".to_string()));
        assert!(plan.packages.contains("acacia-render"));
        assert!(plan.packages.contains("acacia-render2d"));
        assert!(!plan.packages.contains("acacia-render3d"));
        assert_eq!(plan.manifest.mode, "2d");
        let features = editor_cargo_features_for_packages(&plan.packages);
        assert!(features.contains(&"editor-package-acacia-render2d".to_string()));
        assert!(!features.contains(&"editor-package-acacia-render3d".to_string()));
    }

    #[test]
    fn editor_build_plan_resolves_custom_ui_package() {
        let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let profile_root = editor_build_profile_root(&workspace);

        let plan = resolve_editor_build_plan(&profile_root, "acacia-ui").unwrap();

        assert_eq!(plan.source, "custom");
        assert_eq!(plan.mode, "custom");
        assert_eq!(plan.profile_name, None);
        assert!(plan.packages.contains("acacia-editor"));
        assert!(plan.packages.contains("acacia-render"));
        assert!(plan.packages.contains("acacia-ui"));
        assert!(!plan.packages.contains("acacia-render2d"));
        let features = editor_cargo_features_for_packages(&plan.packages);
        assert!(features.contains(&"editor-package-acacia-render".to_string()));
        assert!(features.contains(&"editor-package-acacia-ui".to_string()));
        assert!(!features.contains(&"editor-package-acacia-render2d".to_string()));
    }

    #[test]
    fn editor_build_plan_resolves_package_lists() {
        let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let profile_root = editor_build_profile_root(&workspace);

        let plan = resolve_editor_build_plan(&profile_root, "acacia-render2d,acacia-ui").unwrap();

        assert_eq!(plan.source, "custom");
        assert_eq!(plan.mode, "custom");
        assert_eq!(plan.profile_name, None);
        assert!(plan.packages.contains("acacia-editor"));
        assert!(plan.packages.contains("acacia-render2d"));
        assert!(plan.packages.contains("acacia-ui"));
        assert!(!plan.packages.contains("acacia-render3d"));
    }

    #[test]
    fn editor_build_plan_rejects_unknown_selection() {
        let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let profile_root = editor_build_profile_root(&workspace);

        let err = resolve_editor_build_plan(&profile_root, "does-not-exist").unwrap_err();

        assert!(err.contains("was not found"));
    }

    #[test]
    fn fast_tier_is_a_baseline_repository_gate() {
        let steps = fast_steps();
        assert!(steps.iter().any(|step| step.name == "rustfmt check"));
        assert!(steps
            .iter()
            .any(|step| step.name == "editor baseline clippy"));
        assert!(steps
            .iter()
            .any(|step| step.name == "editor crate unit and integration tests"));
        assert!(steps
            .iter()
            .any(|step| step.name == "editor runtime ordinary tests"));
        assert!(steps
            .iter()
            .any(|step| step.name == "editor shell unit tests"));
        assert!(steps.iter().any(|step| step.name == "C# Engine tests"));
        assert!(steps.iter().any(|step| step.name == "C# Editor tests"));
        assert!(steps
            .iter()
            .any(|step| step.name == "C# FieldScanner tests"));
        assert!(steps
            .iter()
            .any(|step| step.name == "generated FFI binding consistency"));
    }

    #[test]
    fn parses_actions_options() {
        let options = ActionOptions::parse(vec!["--coverage".into(), "--json".into()]).unwrap();
        assert!(options.coverage);
        assert!(options.json);

        let help = ActionOptions::parse(vec!["help".into()]).unwrap();
        assert!(help.help);

        assert!(ActionOptions::parse(vec!["--bad".into()]).is_err());
    }

    #[test]
    fn filters_verify_steps_by_name_command_and_args() {
        let steps = vec![
            Step::command("alpha unit", "cargo", vec!["test", "alpha"]),
            Step::command("beta render", "cargo", vec!["test", "viewport_render"]),
            Step::command("gamma shell", "sh", vec!["-c", "true"]),
        ];

        let only = filter_steps(steps.clone(), &["viewport".into()], &[]).unwrap();
        assert_eq!(only.len(), 1);
        assert_eq!(only[0].name, "beta render");

        let skipped = filter_steps(steps.clone(), &[], &["cargo".into()]).unwrap();
        assert_eq!(skipped.len(), 1);
        assert_eq!(skipped[0].name, "gamma shell");

        assert!(filter_steps(steps, &["missing".into()], &[]).is_err());
    }

    #[test]
    fn verify_plan_json_describes_selected_steps() {
        let options = VerifyOptions::parse(vec![
            "gpu".into(),
            "--dry-run".into(),
            "--json".into(),
            "--timeout=12".into(),
        ])
        .unwrap();
        let steps = filter_steps(options.tier.steps(), &["readback".into()], &[]).unwrap();
        let plan = verify_plan_json(options.tier, &steps, &options);

        assert_eq!(plan["tier"], "gpu");
        assert_eq!(plan["mode"], "dry-run");
        assert_eq!(plan["steps"].as_array().unwrap().len(), 1);
        assert_eq!(plan["steps"][0]["timeoutSeconds"], 12);
        assert_eq!(plan["steps"][0]["requires"], "headless");
    }

    #[test]
    fn step_run_writes_stdout_and_stderr_logs() {
        let temp = tempfile::tempdir().unwrap();
        let step = Step::command(
            "controlled output",
            "sh",
            vec!["-c", "printf stdout-line; printf stderr-line >&2"],
        );

        let report = step
            .run(
                temp.path(),
                &StepRunConfig {
                    index: 0,
                    timeout: Duration::from_secs(5),
                    log_dir: Some(temp.path()),
                },
            )
            .unwrap();

        assert_eq!(report.outcome, StepOutcome::Passed);
        let stdout = std::fs::read_to_string(report.stdout_log.unwrap()).unwrap();
        let stderr = std::fs::read_to_string(report.stderr_log.unwrap()).unwrap();
        assert_eq!(stdout, "stdout-line");
        assert_eq!(stderr, "stderr-line");
    }

    #[test]
    fn step_run_classifies_nonzero_exit() {
        let temp = tempfile::tempdir().unwrap();
        let step = Step::command("controlled failure", "sh", vec!["-c", "exit 7"]);

        let report = step
            .run(
                temp.path(),
                &StepRunConfig {
                    index: 1,
                    timeout: Duration::from_secs(5),
                    log_dir: Some(temp.path()),
                },
            )
            .unwrap();

        assert_eq!(
            report.outcome,
            StepOutcome::Failed("exit status 7".to_string())
        );
    }

    #[test]
    fn step_run_classifies_timeout() {
        let temp = tempfile::tempdir().unwrap();
        let step = Step::command("controlled timeout", "sh", vec!["-c", "sleep 2"]);

        let report = step
            .run(
                temp.path(),
                &StepRunConfig {
                    index: 2,
                    timeout: Duration::from_secs(1),
                    log_dir: Some(temp.path()),
                },
            )
            .unwrap();

        assert_eq!(
            report.outcome,
            StepOutcome::TimedOut(Duration::from_secs(1))
        );
    }

    #[test]
    fn coreclr_steps_are_process_isolated() {
        let steps = coreclr_steps();
        assert_eq!(steps.len(), 4);
        let no_run = coreclr_no_run_steps();
        assert_eq!(no_run.len(), 2);
        for step in no_run {
            assert_eq!(step.program, "cargo");
            assert!(step.args.contains(&"--no-run"), "{}", step.name);
            assert!(!step.args.contains(&"--ignored"), "{}", step.name);
        }
        for step in steps
            .into_iter()
            .filter(|step| step.name.ends_with("play") || step.name.ends_with("injection"))
        {
            assert_eq!(step.program, "cargo");
            assert!(step.args.contains(&"--ignored"), "{}", step.name);
            assert!(step.args.contains(&"--exact"), "{}", step.name);
            assert!(step.args.contains(&"--test-threads=1"), "{}", step.name);
            assert!(step.env.contains(&("RUST_TEST_THREADS", "1")));
            assert!(step.env.contains(&("ACACIA_VERIFY_STRICT_CORECLR", "1")));
            assert!(step.timeout >= Duration::from_secs(300));
        }
    }

    #[test]
    fn gpu_subtiers_match_combined_gpu_tier() {
        assert_eq!(gpu_runtime_steps().len(), 1);
        assert_eq!(gpu_readback_steps().len(), 1);
        assert_eq!(gpu_shell_steps().len(), 1);

        let combined = gpu_steps();
        assert_eq!(combined.len(), 3);
        assert_eq!(VerifyTier::GpuRuntime.steps(), gpu_runtime_steps());
        assert_eq!(VerifyTier::GpuReadback.steps(), gpu_readback_steps());
        assert_eq!(VerifyTier::GpuShell.steps(), gpu_shell_steps());
    }

    #[test]
    fn replay_tier_is_route_schema_and_session_focused() {
        let steps = replay_steps();
        assert_eq!(steps.len(), 4);
        assert!(steps
            .iter()
            .any(|step| step.args.contains(&"protocol::tests::")));
        assert!(steps
            .iter()
            .any(|step| step.args.contains(&"route_descriptor_contract")));
        assert!(steps
            .iter()
            .any(|step| step.args.contains(&"route_schema_and_session_replay")));
        assert!(steps.iter().any(|step| step
            .args
            .contains(&"editor::session_log_records_replayable_requests_and_responses")));
    }

    #[test]
    fn ui_doc_and_input_tiers_are_focused_on_route_snapshots() {
        let ui_doc = ui_doc_steps();
        assert_eq!(ui_doc.len(), 1);
        assert!(ui_doc[0].args.contains(&"ux_snapshots"));
        assert!(ui_doc[0].args.contains(&"ui_document_style"));

        let input = input_steps();
        assert_eq!(input.len(), 2);
        assert!(input.iter().any(|step| step.args.contains(&"input_route")));
        assert!(input
            .iter()
            .any(|step| step.args.contains(&"input_injection") && step.args.contains(&"--no-run")));
    }

    #[test]
    fn viewport_tier_stays_headless_and_model_focused() {
        let steps = viewport_steps();
        assert_eq!(steps.len(), 3);
        assert!(steps.iter().all(|step| step.kind == StepKind::Command));
        assert!(steps.iter().any(|step| step
            .args
            .contains(&"scaled_overlay_pointer_maps_viewport_position_to_canvas_layout")));
        assert!(steps.iter().any(|step| step
            .args
            .contains(&"reload_world_does_not_accumulate_entities")));
        assert!(steps.iter().any(|step| step
            .args
            .contains(&"execute_command_runs_builtins_on_preview_world")));
    }

    #[test]
    fn tilemap_tier_covers_viewport_prep_collision_and_shader_contracts() {
        let steps = tilemap_steps();
        assert_eq!(steps.len(), 6);
        assert!(steps
            .iter()
            .any(|step| step.args.contains(&"visible_range")));
        assert!(steps.iter().any(|step| step.args.contains(&"frame_prep")));
        assert!(steps.iter().any(|step| step
            .args
            .contains(&"isometric_cell_from_local_picks_the_containing_diamond")));
        assert!(steps.iter().any(|step| step.args.contains(&"end_to_end")));
        assert!(steps
            .iter()
            .any(|step| step.args.contains(&"collision_integration")));
        assert!(steps.iter().any(|step| step.args.contains(&"shader_parse")));
    }

    #[test]
    fn heavy_and_ui_steps_are_process_isolated_with_timeouts() {
        for step in gpu_steps()
            .into_iter()
            .chain(replay_steps())
            .chain(ui_doc_steps())
            .chain(input_steps())
            .chain(viewport_steps())
            .chain(tilemap_steps())
            .chain(ui_linux_steps())
            .chain(ui_mac_steps())
            .chain(dogfood_steps())
            .chain(dogfood_runtime_steps())
            .chain(release_steps())
            .chain(build_matrix_steps())
            .chain(device_smoke_steps())
        {
            assert_eq!(step.program, "cargo");
            assert!(step.timeout >= Duration::from_secs(60), "{}", step.name);
        }
    }

    #[test]
    fn all_tier_deduplicates_shared_steps() {
        let steps = VerifyTier::AllAvailable.steps();
        let session_tests = steps
            .iter()
            .filter(|step| step.name == "editor CLI session tests")
            .count();
        assert_eq!(session_tests, 1);
    }

    #[test]
    fn platform_aggregate_tiers_keep_native_requirements_scoped() {
        let mac = VerifyTier::Mac.steps();
        assert!(mac
            .iter()
            .any(|step| step.kind == StepKind::UiSessionRequired(UiPlatform::MacOs)));
        assert!(!mac
            .iter()
            .any(|step| step.kind == StepKind::UiSessionRequired(UiPlatform::LinuxKde)));

        let linux = VerifyTier::Linux.steps();
        assert!(linux
            .iter()
            .any(|step| step.kind == StepKind::UiSessionRequired(UiPlatform::LinuxKde)));
        assert!(!linux
            .iter()
            .any(|step| step.kind == StepKind::UiSessionRequired(UiPlatform::MacOs)));

        let android = VerifyTier::Android.steps();
        assert_eq!(android, headless_validation_steps());
    }

    #[test]
    fn all_available_reports_unavailable_without_failing() {
        let report = StepReport {
            name: "missing platform".to_string(),
            command: vec!["probe".to_string()],
            duration: Duration::from_millis(1),
            outcome: StepOutcome::Unavailable("not on this host".to_string()),
            stdout_log: None,
            stderr_log: None,
        };
        let available = VerifySummary {
            tier: VerifyTier::AllAvailable,
            duration: Duration::from_millis(1),
            log_dir: PathBuf::from("target/test"),
            reports: vec![report.clone()],
        };
        let strict = VerifySummary {
            tier: VerifyTier::AllStrict,
            duration: Duration::from_millis(1),
            log_dir: PathBuf::from("target/test"),
            reports: vec![report],
        };

        assert!(available.passed());
        assert!(!strict.passed());
    }

    #[test]
    fn every_action_has_non_happy_path_coverage() {
        assert!(
            ACTIONS.len() >= 110,
            "action inventory should stay explicit"
        );
        for spec in ACTIONS {
            assert!(
                spec.cases.iter().any(|case| case.is_non_happy_path()),
                "{} / {} only covers the happy path",
                spec.category,
                spec.action
            );
        }
    }

    #[test]
    fn linux_ui_tier_is_graphical_session_gated() {
        let steps = ui_linux_steps();
        assert_eq!(steps.len(), 3);
        assert!(steps
            .iter()
            .all(|step| step.kind == StepKind::UiSessionRequired(UiPlatform::LinuxKde)));
    }

    #[test]
    fn mac_ui_tier_is_graphical_session_gated() {
        let steps = ui_mac_steps();
        assert_eq!(steps.len(), 4);
        assert!(steps
            .iter()
            .all(|step| step.kind == StepKind::UiSessionRequired(UiPlatform::MacOs)));
        assert!(steps
            .iter()
            .any(|step| step.name == "macOS native editor window automation"));
    }

    #[test]
    fn dogfood_tier_has_no_sample_backed_steps() {
        let steps = dogfood_steps();
        assert!(steps.is_empty());
    }

    #[test]
    fn dogfood_runtime_tier_is_process_isolated() {
        let steps = dogfood_runtime_steps();
        assert_eq!(steps.len(), 2);
        assert!(steps[0].args.contains(&"--no-run"));
        assert!(steps[1].args.contains(&"--ignored"));
        assert!(steps[1].args.contains(&"--exact"));
        assert!(steps[1].args.contains(&"--test-threads=1"));
        assert!(steps[1].env.contains(&("RUST_TEST_THREADS", "1")));
        assert!(steps[1]
            .env
            .contains(&("ACACIA_VERIFY_STRICT_CORECLR", "1")));
        assert!(steps
            .iter()
            .any(|step| step.args.contains(&"runtime_api_probe")));
    }

    #[test]
    fn release_tier_covers_build_contracts_before_release_builds() {
        let steps = release_steps();
        assert_eq!(steps.len(), 5);
        assert!(steps.iter().any(|step| step.args.contains(&"platform::")));
        assert!(steps
            .iter()
            .any(|step| step.args.contains(&"bundle::test_bundle_")));
        assert!(steps
            .iter()
            .any(|step| step.args.contains(&"run_streaming_command")));
        assert!(steps
            .iter()
            .any(|step| step.args == vec!["build", "-p", "acacia-cli", "--release"]));
        assert!(steps
            .iter()
            .any(|step| step.args == vec!["build", "-p", "acacia-editor-shell", "--release"]));
    }

    #[test]
    fn build_matrix_tier_has_no_sample_backed_player_targets() {
        let steps = build_matrix_steps();
        assert!(steps.is_empty());
    }

    #[test]
    fn device_smoke_tier_has_no_sample_backed_launches() {
        let steps = device_smoke_steps();
        assert!(steps.is_empty());
    }

    #[test]
    fn device_smoke_dry_run_reports_device_requirements() {
        let options = VerifyOptions::parse(vec![
            "device-smoke".into(),
            "--dry-run".into(),
            "--json".into(),
        ])
        .unwrap();
        let steps = options.tier.steps();
        let plan = verify_plan_json(options.tier, &steps, &options);

        assert_eq!(plan["tier"], "device-smoke");
        assert_eq!(plan["steps"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn action_case_labels_are_stable() {
        assert_eq!(CaseKind::Failure.label(), "failure");
        assert_eq!(CaseKind::UndoRedo.label(), "undo-redo");
        assert_eq!(CaseKind::Unavailable.label(), "unavailable");
    }

    #[test]
    fn action_coverage_marks_linux_native_gui_work_deferred() {
        let linux = action_coverage(find_action(
            "linux-ui",
            "drive KDE window focus keyboard pointer canvas hit testing and text input",
        ));
        assert_eq!(linux.status, CoverageStatus::Deferred);
        assert!(linux.tiers.contains(&"ui-linux"));
        assert!(linux.detail.contains("real KDE"));
    }

    #[test]
    fn action_coverage_marks_macos_native_preflight_and_readback_as_runnable() {
        let preflight =
            action_coverage(find_action("mac-ui", "detect logged-in macOS GUI session"));
        assert_eq!(preflight.status, CoverageStatus::Covered);
        assert_eq!(preflight.tiers, TIERS_UI_MAC);

        let native = action_coverage(find_action(
            "mac-ui",
            "assert menu event loop focus keyboard and pointer delivery",
        ));
        assert_eq!(native.status, CoverageStatus::Covered);
        assert_eq!(native.tiers, TIERS_UI_MAC);
        assert!(native.detail.contains("native mouse/key events"));

        let readback = action_coverage(find_action(
            "mac-ui",
            "verify Metal adapter and viewport render readback",
        ));
        assert_eq!(readback.status, CoverageStatus::Covered);
        assert_eq!(readback.tiers, TIERS_UI_MAC);

        let resize = action_coverage(find_action("mac-ui", "verify viewport resize readback"));
        assert_eq!(resize.status, CoverageStatus::Covered);
        assert_eq!(resize.tiers, TIERS_UI_MAC);
    }

    #[test]
    fn action_coverage_marks_runtime_probe_wired_and_removed_samples_deferred() {
        let linux_player = action_coverage(find_action("build", "build Linux player"));
        assert_eq!(linux_player.status, CoverageStatus::Deferred);
        assert_eq!(linux_player.tiers, TIERS_BUILD_MATRIX);

        let runtime_window_mouse = action_coverage(find_action(
            "dogfood-runtime",
            "exercise runtime asset server window keyboard and mouse APIs from scripts",
        ));
        assert_eq!(runtime_window_mouse.status, CoverageStatus::Covered);
        assert_eq!(runtime_window_mouse.tiers, TIERS_DOGFOOD_RUNTIME);

        let dogfood_artifacts = action_coverage(find_action(
            "dogfood",
            "step read save load and build Linux and macOS artifacts",
        ));
        assert_eq!(dogfood_artifacts.status, CoverageStatus::Deferred);
        assert_eq!(dogfood_artifacts.tiers, TIERS_DOGFOOD);

        let ios_sim_smoke = action_coverage(find_action(
            "device-smoke",
            "launch iOS simulator build once",
        ));
        assert_eq!(ios_sim_smoke.status, CoverageStatus::Deferred);
        assert_eq!(ios_sim_smoke.tiers, TIERS_DEVICE_SMOKE);
    }

    #[test]
    fn action_coverage_maps_headless_work_to_runnable_tiers() {
        let project = action_coverage(find_action("project", "create project"));
        assert_eq!(project.status, CoverageStatus::Covered);
        assert!(project.tiers.contains(&"editor"));

        let render = action_coverage(find_action("play", "render frame"));
        assert_eq!(render.status, CoverageStatus::Covered);
        assert_eq!(render.tiers, TIERS_GPU_RUNTIME);

        let tilemap = action_coverage(find_action(
            "tilemap",
            "parse tilemap shaders and reject shader contract drift",
        ));
        assert_eq!(tilemap.status, CoverageStatus::Covered);
        assert_eq!(tilemap.tiers, TIERS_TILEMAP);

        let target_validation =
            action_coverage(find_action("build", "reject invalid target or profile"));
        assert_eq!(target_validation.status, CoverageStatus::Covered);
        assert_eq!(target_validation.tiers, TIERS_RELEASE);
    }

    #[test]
    fn every_action_has_explicit_coverage_and_known_tiers() {
        for spec in ACTIONS {
            let coverage = action_coverage(spec);
            assert_ne!(
                coverage.detail, UNMAPPED_COVERAGE_DETAIL,
                "{} / {} has no explicit coverage mapping",
                spec.category, spec.action
            );
            assert!(
                !coverage.detail.is_empty(),
                "{} / {} has no coverage detail",
                spec.category,
                spec.action
            );
            for tier in coverage.tiers {
                VerifyTier::parse(tier).unwrap_or_else(|err| {
                    panic!(
                        "{} / {} references unknown verifier tier {tier}: {err}",
                        spec.category, spec.action
                    )
                });
            }
        }
    }

    #[test]
    fn actions_json_includes_coverage_status_and_tiers() {
        let value = actions_json();
        let actions = value["actions"].as_array().unwrap();
        assert_eq!(actions.len(), ACTIONS.len());

        let render = actions
            .iter()
            .find(|item| item["category"] == "play" && item["action"] == "render frame")
            .unwrap();
        assert_eq!(render["coverage"]["status"], "covered");
        assert!(render["coverage"]["tiers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|tier| tier.as_str() == Some("gpu-runtime")));

        let linux_ui = actions
            .iter()
            .find(|item| {
                item["category"] == "linux-ui"
                    && item["action"] == "launch editor shell and detect window"
            })
            .unwrap();
        assert_eq!(linux_ui["coverage"]["status"], "deferred");
    }

    #[test]
    fn linux_kde_probe_reports_specific_unavailable_reasons() {
        assert_eq!(
            linux_kde_session_unavailable_from(
                None,
                None,
                Some(OsStr::new("/run/user/1000")),
                Some("KDE"),
                None
            )
            .unwrap(),
            "no DISPLAY or WAYLAND_DISPLAY in this session"
        );
        assert_eq!(
            linux_kde_session_unavailable_from(
                Some(OsStr::new(":0")),
                None,
                None,
                Some("KDE"),
                None
            )
            .unwrap(),
            "no XDG_RUNTIME_DIR for the user session bus"
        );
        assert!(linux_kde_session_unavailable_from(
            Some(OsStr::new(":0")),
            None,
            Some(OsStr::new("/run/user/1000")),
            Some("GNOME"),
            None
        )
        .unwrap()
        .contains("expected KDE"));
        assert!(linux_kde_session_unavailable_from(
            None,
            Some(OsStr::new("wayland-0")),
            Some(OsStr::new("/run/user/1000")),
            Some("KDE"),
            Some("x11")
        )
        .unwrap()
        .contains("expected wayland"));
        assert!(linux_kde_session_unavailable_from(
            None,
            Some(OsStr::new("wayland-0")),
            Some(OsStr::new("/run/user/1000")),
            Some("KDE"),
            Some("wayland")
        )
        .is_none());
        assert!(linux_kde_session_unavailable_from(
            Some(OsStr::new(":0")),
            None,
            Some(OsStr::new("/run/user/1000")),
            Some("KDE"),
            Some("x11")
        )
        .is_none());
    }

    #[test]
    fn macos_probe_reports_specific_unavailable_reasons() {
        assert!(macos_gui_session_unavailable_from(
            Some("127.0.0.1 1 127.0.0.1 2"),
            Some(OsStr::new("/Users/acacia")),
            Some(OsStr::new("/var/folders/t")),
            None
        )
        .unwrap()
        .contains("logged-in macOS GUI session is not visible"));
        assert_eq!(
            macos_gui_session_unavailable_from(
                None,
                None,
                Some(OsStr::new("/var/folders/t")),
                Some(OsStr::new("0x1F5:0x0:0x0"))
            )
            .unwrap(),
            "HOME is not set for the macOS GUI user"
        );
        assert_eq!(
            macos_gui_session_unavailable_from(
                None,
                Some(OsStr::new("/Users/acacia")),
                None,
                Some(OsStr::new("0x1F5:0x0:0x0"))
            )
            .unwrap(),
            "TMPDIR is not set for the macOS GUI user"
        );
        assert!(macos_gui_session_unavailable_from(
            None,
            Some(OsStr::new("/Users/acacia")),
            Some(OsStr::new("/var/folders/t")),
            None
        )
        .unwrap()
        .contains("AppKit"));
        assert!(macos_gui_session_unavailable_from(
            None,
            Some(OsStr::new("/Users/acacia")),
            Some(OsStr::new("/var/folders/t")),
            Some(OsStr::new("0x1F5:0x0:0x0"))
        )
        .is_none());
        assert!(macos_gui_session_unavailable_from(
            Some("127.0.0.1 1 127.0.0.1 2"),
            Some(OsStr::new("/Users/acacia")),
            Some(OsStr::new("/var/folders/t")),
            Some(OsStr::new("0x1F5:0x0:0x0"))
        )
        .is_none());
    }

    #[test]
    fn program_lookup_reports_missing_helpers() {
        let temp = tempfile::tempdir().unwrap();
        let helper = temp.path().join("helper");
        std::fs::write(&helper, "#!/bin/sh\n").unwrap();

        assert!(program_exists_in_path(
            "helper",
            &std::env::join_paths([temp.path()]).unwrap()
        ));
        assert!(!program_exists_in_path(
            "missing",
            &std::env::join_paths([temp.path()]).unwrap()
        ));
        assert_eq!(
            missing_programs_in_path(
                &["helper", "missing"],
                &std::env::join_paths([temp.path()]).unwrap()
            ),
            vec!["missing"]
        );
    }

    fn find_action(category: &str, action: &str) -> &'static ActionSpec {
        ACTIONS
            .iter()
            .find(|spec| spec.category == category && spec.action == action)
            .unwrap_or_else(|| panic!("missing action {category} / {action}"))
    }

    #[test]
    #[ignore = "requires a live Linux KDE graphical session"]
    fn linux_ui_preflight() {
        if let Some(message) = linux_kde_session_unavailable() {
            panic!("{message}");
        }
        for program in [
            "dbus-run-session",
            "gdbus",
            "busctl",
            "spectacle",
            "import",
            "xdotool",
        ] {
            assert!(
                program_exists(program),
                "missing Linux UI validation helper on PATH: {program}"
            );
        }
    }

    #[test]
    #[ignore = "requires a logged-in macOS GUI session"]
    fn mac_ui_preflight() {
        if let Some(message) = macos_gui_session_unavailable() {
            panic!("{message}");
        }
        for program in ["open", "osascript", "screencapture"] {
            assert!(
                program_exists(program),
                "missing macOS UI validation helper on PATH: {program}"
            );
        }
    }

    #[test]
    #[ignore = "requires a logged-in macOS GUI session with Accessibility/Input Monitoring permission"]
    fn mac_ui_native_editor_smoke() {
        if let Some(message) = macos_gui_session_unavailable() {
            panic!("{message}");
        }
        for program in ["open", "osascript", "screencapture"] {
            assert!(
                program_exists(program),
                "missing macOS UI validation helper on PATH: {program}"
            );
        }

        let root = workspace_root().expect("workspace root");
        let staged_project = tempfile::Builder::new()
            .prefix("acacia-mac-ui-project-")
            .tempdir_in(std::env::temp_dir())
            .expect("create mac UI smoke project staging dir");
        let source_project = root.join("samples/scaffold-project");
        let project = staged_project.path().join("scaffold-project");
        copy_dir_recursive(&source_project, &project)
            .expect("stage scaffold project outside macOS protected user folders");
        let artifact_dir = root
            .join("target/acacia-dev/mac-ui-native-editor-smoke")
            .join(std::process::id().to_string());
        let _ = std::fs::remove_dir_all(&artifact_dir);
        std::fs::create_dir_all(&artifact_dir).expect("create mac UI smoke artifact dir");
        let socket = PathBuf::from(format!("/tmp/acacia-ui-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&socket);

        build_macos_editor_app(&root);
        let app_dir = root.join("target/dev-app/acacia.app");
        assert!(app_dir.is_dir(), "missing app bundle {}", app_dir.display());
        let mut app = launch_macos_editor_app(&root, &app_dir, &project, &socket, &artifact_dir);

        wait_for_live_editor(&socket, Duration::from_secs(45));
        let (process, window) = wait_for_macos_editor_window(Duration::from_secs(45));
        activate_macos_process(&process);
        assert!(
            window.width >= 640.0 && window.height >= 480.0,
            "native window is too small: {window:?}"
        );

        let menus = macos_menu_bar_items(&process);
        for expected in ["File", "Edit", "Window"] {
            assert!(
                menus.iter().any(|menu| menu == expected),
                "native menu bar missing {expected:?}; saw {menus:?}"
            );
        }

        let screenshot = artifact_dir.join("native-window.png");
        capture_macos_screenshot(&screenshot);
        assert!(
            std::fs::metadata(&screenshot)
                .map(|metadata| metadata.len() > 0)
                .unwrap_or(false),
            "screenshot artifact was not written: {}",
            screenshot.display()
        );

        let accessibility_tree = macos_accessibility_tree(&process);
        assert!(
            !accessibility_tree.trim().is_empty(),
            "accessibility tree dump was empty for process {:?}",
            process
        );
        std::fs::write(
            artifact_dir.join("accessibility-tree.txt"),
            accessibility_tree,
        )
        .expect("write accessibility tree artifact");

        open_and_cancel_macos_file_dialog(&process);

        let selected = live_value(
            &socket,
            serde_json::json!({
                "api": "Acacia.Editor.Dock.SelectPanel",
                "arguments": { "panel": "game-view" }
            }),
        );
        assert_eq!(selected["panel"].as_str(), Some("game-view"));

        let snapshot = live_value(
            &socket,
            serde_json::json!({ "api": "Acacia.Editor.Headless.Snapshot" }),
        );
        let project_path = snapshot["projectPath"].as_str().unwrap_or_default();
        let expected_project = project.canonicalize().unwrap_or_else(|_| project.clone());
        let actual_project = Path::new(project_path)
            .canonicalize()
            .unwrap_or_else(|_| PathBuf::from(project_path));
        assert!(
            actual_project == expected_project,
            "native editor opened unexpected project: expected {}, snapshot={snapshot}",
            expected_project.display()
        );

        let build_request = serde_json::json!({ "api": "Acacia.Editor.Build.BuildScripts" });
        let build_response = live_request(&socket, &build_request)
            .unwrap_or_else(|err| panic!("live request failed to send {build_request}: {err}"));
        if !build_response["error"].is_null() {
            let jobs = live_value(
                &socket,
                serde_json::json!({ "api": "Acacia.Editor.Service.Jobs.List" }),
            );
            let console = live_value(
                &socket,
                serde_json::json!({ "api": "Acacia.Editor.Diagnostics.EditorConsole.GetEntries" }),
            );
            panic!(
                "BuildScripts failed before native play validation: request={build_request} \
                 response={build_response} snapshot={snapshot} jobs={jobs} console={console}"
            );
        }
        let build = build_response["value"].clone();
        let job_id = build["jobId"]
            .as_u64()
            .unwrap_or_else(|| panic!("BuildScripts did not return a job id: {build}"));
        wait_for_editor_job(&socket, job_id, Duration::from_secs(180));

        let play = live_value(
            &socket,
            serde_json::json!({
                "api": "Acacia.Editor.GameView.Play",
                "arguments": { "action": "enter" }
            }),
        );
        assert_eq!(play["playing"].as_bool(), Some(true), "play state: {play}");
        assert_eq!(play["active"].as_bool(), Some(true), "play state: {play}");

        activate_macos_process(&process);
        let point = window.game_view_stage_point();
        let mut input_guard = MacInputGuard::default();
        macos_mouse_move(point.0, point.1);
        macos_mouse_down(point.0, point.1);
        input_guard.mouse_down = Some(point);
        std::thread::sleep(Duration::from_millis(250));

        let pointer_state = live_value(
            &socket,
            serde_json::json!({ "api": "Acacia.Editor.GameView.InputState" }),
        );
        assert_eq!(
            pointer_state["active"].as_bool(),
            Some(true),
            "input state: {pointer_state}"
        );
        assert_json_array_contains(
            &pointer_state["mouseHeld"],
            "Mouse/LeftButton",
            "native mouse down did not reach Game View input",
        );
        let mouse_position = json_number_pair(&pointer_state["mousePosition"])
            .unwrap_or_else(|| panic!("invalid mouse position: {pointer_state}"));
        assert!(
            mouse_position.0 > 0.0 && mouse_position.1 > 0.0,
            "native pointer produced invalid runtime position: {pointer_state}"
        );

        macos_key_down(MAC_KEY_W);
        input_guard.key_down = Some(MAC_KEY_W);
        std::thread::sleep(Duration::from_millis(250));
        let key_state = live_value(
            &socket,
            serde_json::json!({ "api": "Acacia.Editor.GameView.InputState" }),
        );
        assert_json_array_contains(
            &key_state["keyboardHeld"],
            "Keyboard/W",
            "native key down did not reach Game View input",
        );

        input_guard.release_all();
        let _ = live_value(
            &socket,
            serde_json::json!({
                "api": "Acacia.Editor.GameView.Play",
                "arguments": { "action": "exit" }
            }),
        );

        activate_macos_process(&process);
        macos_key_chord(&[MAC_MOD_COMMAND], MAC_KEY_Q);
        assert!(
            app.wait_for_exit(Duration::from_secs(10)),
            "native Command-Q did not terminate the editor; log: {}",
            app.log_path.display()
        );
    }

    #[derive(Debug)]
    struct MacProcessInfo {
        pid: u64,
    }

    #[derive(Debug)]
    struct MacWindowInfo {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    }

    impl MacWindowInfo {
        fn game_view_stage_point(&self) -> (f64, f64) {
            (
                self.x + self.width * 0.49,
                self.y + (self.height * 0.32).clamp(180.0, self.height - 160.0),
            )
        }
    }

    struct MacAppGuard {
        child: Option<std::process::Child>,
        log_path: PathBuf,
        home_path: PathBuf,
    }

    impl MacAppGuard {
        fn wait_for_exit(&mut self, timeout: Duration) -> bool {
            let Some(child) = self.child.as_mut() else {
                return true;
            };
            match child.wait_timeout(timeout) {
                Ok(Some(_)) => {
                    self.child = None;
                    true
                }
                Ok(None) | Err(_) => false,
            }
        }
    }

    impl Drop for MacAppGuard {
        fn drop(&mut self) {
            if let Some(child) = self.child.as_mut() {
                if !matches!(child.try_wait(), Ok(Some(_))) {
                    request_macos_editor_quit();
                    let _ = child.wait_timeout(Duration::from_secs(2));
                }
                if !matches!(child.try_wait(), Ok(Some(_))) {
                    let _ = child.kill();
                    let _ = child.wait();
                }
            }
            let _ = std::fs::remove_dir_all(&self.home_path);
        }
    }

    #[derive(Default)]
    struct MacInputGuard {
        mouse_down: Option<(f64, f64)>,
        key_down: Option<u16>,
    }

    impl MacInputGuard {
        fn release_all(&mut self) {
            if let Some(key_code) = self.key_down.take() {
                macos_key_up(key_code);
            }
            if let Some((x, y)) = self.mouse_down.take() {
                macos_mouse_up(x, y);
            }
        }
    }

    impl Drop for MacInputGuard {
        fn drop(&mut self) {
            self.release_all();
        }
    }

    const MAC_KEY_W: u16 = 13;
    const MAC_KEY_Q: u16 = 12;
    const MAC_KEY_ESCAPE: u16 = 53;
    const MAC_MOD_COMMAND: u32 = 1 << 20;

    fn build_macos_editor_app(root: &Path) {
        let status = Command::new(root.join("scripts/build-editor.sh"))
            .current_dir(root)
            .status()
            .expect("start macOS editor app bundler");
        assert!(status.success(), "build-editor.sh failed with {status}");
    }

    fn launch_macos_editor_app(
        root: &Path,
        app_dir: &Path,
        project: &Path,
        socket: &Path,
        artifact_dir: &Path,
    ) -> MacAppGuard {
        let log_path = artifact_dir.join("acacia-editor-shell.log");
        let log = std::fs::File::create(&log_path).expect("create editor shell log");
        let stderr = log.try_clone().expect("clone editor shell log");
        let home = std::env::temp_dir().join(format!("acacia-ui-home-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).expect("create isolated mac UI smoke HOME");
        let child = Command::new("open")
            .current_dir(root)
            .arg("-n")
            .arg("-W")
            .arg(app_dir)
            .env("HOME", &home)
            .env("ACACIA_EDITOR_PROJECT", project)
            .env("ACACIA_EDITOR_SHELL_SERVE", socket)
            .stdout(Stdio::from(log))
            .stderr(Stdio::from(stderr))
            .spawn()
            .expect("launch bundled macOS editor app");
        MacAppGuard {
            child: Some(child),
            log_path,
            home_path: home,
        }
    }

    fn copy_dir_recursive(source: &Path, destination: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(destination)?;
        for entry in std::fs::read_dir(source)? {
            let entry = entry?;
            let source_path = entry.path();
            let destination_path = destination.join(entry.file_name());
            let file_type = entry.file_type()?;
            if file_type.is_dir() {
                copy_dir_recursive(&source_path, &destination_path)?;
            } else if file_type.is_file() {
                std::fs::copy(&source_path, &destination_path)?;
            }
        }
        Ok(())
    }

    fn wait_for_live_editor(socket: &Path, timeout: Duration) {
        let started = Instant::now();
        while started.elapsed() < timeout {
            if socket.exists() {
                if let Ok(value) = live_request(
                    socket,
                    &serde_json::json!({ "api": "Acacia.Editor.Headless.DescribeRoutes" }),
                ) {
                    if value["error"].is_null() {
                        return;
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        panic!(
            "live editor socket did not become ready: {}",
            socket.display()
        );
    }

    fn live_value(socket: &Path, request: serde_json::Value) -> serde_json::Value {
        let response = live_request(socket, &request)
            .unwrap_or_else(|err| panic!("live request failed to send {request}: {err}"));
        assert!(
            response["error"].is_null(),
            "live request returned error for {request}: {response}"
        );
        response["value"].clone()
    }

    fn live_request(
        socket: &Path,
        request: &serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        use std::io::{BufRead, Write};
        use std::os::unix::net::UnixStream;

        let mut stream =
            UnixStream::connect(socket).map_err(|err| format!("connect socket: {err}"))?;
        let line =
            serde_json::to_string(request).map_err(|err| format!("encode request: {err}"))?;
        stream
            .write_all(line.as_bytes())
            .and_then(|_| stream.write_all(b"\n"))
            .and_then(|_| stream.flush())
            .map_err(|err| format!("write request: {err}"))?;
        let mut reader = std::io::BufReader::new(stream);
        let mut response = String::new();
        reader
            .read_line(&mut response)
            .map_err(|err| format!("read response: {err}"))?;
        serde_json::from_str(response.trim()).map_err(|err| format!("parse response: {err}"))
    }

    fn wait_for_editor_job(socket: &Path, job_id: u64, timeout: Duration) {
        let started = Instant::now();
        while started.elapsed() < timeout {
            let jobs = live_value(
                socket,
                serde_json::json!({ "api": "Acacia.Editor.Service.Jobs.List" }),
            );
            let Some(job) = jobs
                .as_array()
                .and_then(|jobs| jobs.iter().find(|job| job["id"].as_u64() == Some(job_id)))
            else {
                std::thread::sleep(Duration::from_millis(250));
                continue;
            };
            match job["status"].as_str() {
                Some("Succeeded") => return,
                Some("Failed") | Some("Cancelled") => {
                    panic!("editor job {job_id} did not succeed: {job}")
                }
                _ => std::thread::sleep(Duration::from_millis(250)),
            }
        }
        panic!("timed out waiting for editor job {job_id}");
    }

    fn wait_for_macos_editor_window(timeout: Duration) -> (MacProcessInfo, MacWindowInfo) {
        let started = Instant::now();
        while started.elapsed() < timeout {
            for process in macos_acacia_processes() {
                if let Ok(info) = macos_window_info(&process) {
                    return (process, info);
                }
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        panic!(
            "macOS editor process did not expose a native window; candidates:\n{}",
            macos_acacia_process_diagnostics()
        );
    }

    fn macos_acacia_processes() -> Vec<MacProcessInfo> {
        let script = r#"
tell application "System Events"
    set outputRows to {}
    repeat with proc in processes
        set procName to name of proc as text
        if procName contains "acacia" or procName contains "Acacia" then set end of outputRows to procName & "," & (unix id of proc as text)
    end repeat
    set AppleScript's text item delimiters to linefeed
    return outputRows as text
end tell
"#;
        osascript(script)
            .unwrap_or_default()
            .lines()
            .filter_map(|line| {
                let (_, pid) = line.trim().rsplit_once(',')?;
                Some(MacProcessInfo {
                    pid: pid.trim().parse().ok()?,
                })
            })
            .collect()
    }

    fn macos_acacia_process_diagnostics() -> String {
        let script = r#"
tell application "System Events"
    set outputRows to {}
    repeat with proc in processes
        set procName to name of proc as text
        if procName contains "acacia" or procName contains "Acacia" then
            set windowCount to 0
            try
                set windowCount to count of windows of proc
            end try
            set end of outputRows to procName & "," & (unix id of proc as text) & ",windows=" & (windowCount as text)
        end if
    end repeat
    set AppleScript's text item delimiters to linefeed
    return outputRows as text
end tell
"#;
        osascript(script).unwrap_or_else(|err| format!("diagnostics failed: {err}"))
    }

    fn macos_window_info(process: &MacProcessInfo) -> Result<MacWindowInfo, String> {
        let process = applescript_process_selector(process);
        let script = format!(
            r#"
tell application "System Events"
    tell {process}
        if (count of windows) = 0 then error "no windows"
        tell window 1
            set p to position
            set s to size
            set t to name
            return (item 1 of p as text) & "," & (item 2 of p as text) & "," & (item 1 of s as text) & "," & (item 2 of s as text) & "," & t
        end tell
    end tell
end tell
"#
        );
        let output = osascript(&script)?;
        let parts = output.trim().splitn(5, ',').collect::<Vec<_>>();
        if parts.len() != 5 {
            return Err(format!("unexpected window info: {output}"));
        }
        Ok(MacWindowInfo {
            x: parts[0]
                .parse::<f64>()
                .map_err(|err| format!("parse window x: {err}"))?,
            y: parts[1]
                .parse::<f64>()
                .map_err(|err| format!("parse window y: {err}"))?,
            width: parts[2]
                .parse::<f64>()
                .map_err(|err| format!("parse window width: {err}"))?,
            height: parts[3]
                .parse::<f64>()
                .map_err(|err| format!("parse window height: {err}"))?,
        })
    }

    fn activate_macos_process(process: &MacProcessInfo) {
        let process = applescript_process_selector(process);
        let script = format!(
            r#"
tell application "System Events"
    tell {process}
        set frontmost to true
        if (count of windows) > 0 then perform action "AXRaise" of window 1
    end tell
end tell
"#
        );
        osascript(&script).expect("activate macOS editor process");
        std::thread::sleep(Duration::from_millis(250));
    }

    fn request_macos_editor_quit() {
        let Some(process_info) = macos_acacia_processes().into_iter().next() else {
            return;
        };
        let process = applescript_process_selector(&process_info);
        let script = format!(
            r#"
tell application "System Events"
    tell {process}
        set frontmost to true
    end tell
    keystroke "q" using command down
end tell
"#
        );
        let _ = osascript(&script);
    }

    fn macos_menu_bar_items(process: &MacProcessInfo) -> Vec<String> {
        let process = applescript_process_selector(process);
        let script = format!(
            r#"
tell application "System Events"
    tell {process}
        set outputRows to name of every menu bar item of menu bar 1
        set AppleScript's text item delimiters to linefeed
        return outputRows as text
    end tell
end tell
"#
        );
        osascript(&script)
            .expect("read macOS menu bar items")
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect()
    }

    fn capture_macos_screenshot(path: &Path) {
        let status = Command::new("screencapture")
            .arg("-x")
            .arg(path)
            .status()
            .expect("run screencapture");
        assert!(status.success(), "screencapture failed with {status}");
    }

    fn macos_accessibility_tree(process: &MacProcessInfo) -> String {
        let process = applescript_process_selector(process);
        let script = format!(
            r#"
tell application "System Events"
    tell {process}
        if (count of windows) = 0 then error "no windows"
        set outputRows to {{}}
        set elements to entire contents of window 1
        repeat with elementRef in elements
            set roleText to ""
            set nameText to ""
            try
                set roleText to role of elementRef as text
            end try
            try
                set nameText to name of elementRef as text
            end try
            set end of outputRows to roleText & " " & nameText
            if (count of outputRows) > 500 then exit repeat
        end repeat
        set AppleScript's text item delimiters to linefeed
        return outputRows as text
    end tell
end tell
"#
        );
        osascript(&script).expect("dump macOS accessibility tree")
    }

    fn open_and_cancel_macos_file_dialog(process: &MacProcessInfo) {
        activate_macos_process(process);
        let before = macos_dialog_counts(process);
        let process_selector = applescript_process_selector(process);
        let script = format!(
            r#"
tell application "System Events"
    tell {process_selector}
        click menu bar item "File" of menu bar 1
        tell menu "File" of menu bar item "File" of menu bar 1
            repeat with itemRef in menu items
                if (name of itemRef as text) begins with "Open World" then
                    click itemRef
                    return "clicked"
                end if
            end repeat
        end tell
    end tell
end tell
error "Open World menu item not found"
"#
        );
        osascript(&script).expect("open native macOS file dialog from menu");
        wait_for_macos_dialog_change(process, before, Duration::from_secs(10));
        macos_key_chord(&[], MAC_KEY_ESCAPE);
        wait_for_macos_dialog_settled(process, before, Duration::from_secs(10));
    }

    fn macos_dialog_counts(process: &MacProcessInfo) -> (u64, u64) {
        let process = applescript_process_selector(process);
        let script = format!(
            r#"
tell application "System Events"
    tell {process}
        set windowCount to count of windows
        set sheetCount to 0
        repeat with win in windows
            set sheetCount to sheetCount + (count of sheets of win)
        end repeat
        return (windowCount as text) & "," & (sheetCount as text)
    end tell
end tell
"#
        );
        let output = osascript(&script).expect("read macOS dialog counts");
        parse_count_pair(output.trim()).expect("parse macOS dialog counts")
    }

    fn wait_for_macos_dialog_change(
        process: &MacProcessInfo,
        before: (u64, u64),
        timeout: Duration,
    ) {
        let started = Instant::now();
        while started.elapsed() < timeout {
            let now = macos_dialog_counts(process);
            if now.0 > before.0 || now.1 > before.1 {
                return;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        panic!("native file dialog did not appear for process {process:?}");
    }

    fn wait_for_macos_dialog_settled(
        process: &MacProcessInfo,
        before: (u64, u64),
        timeout: Duration,
    ) {
        let started = Instant::now();
        while started.elapsed() < timeout {
            let now = macos_dialog_counts(process);
            if now.0 <= before.0 && now.1 <= before.1 {
                return;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        panic!("native file dialog did not dismiss for process {process:?}");
    }

    fn parse_count_pair(value: &str) -> Option<(u64, u64)> {
        let (first, second) = value.split_once(',')?;
        Some((first.trim().parse().ok()?, second.trim().parse().ok()?))
    }

    fn assert_json_array_contains(value: &serde_json::Value, expected: &str, message: &str) {
        let contains = value
            .as_array()
            .map(|items| items.iter().any(|item| item.as_str() == Some(expected)))
            .unwrap_or(false);
        assert!(contains, "{message}: {value}");
    }

    fn json_number_pair(value: &serde_json::Value) -> Option<(f64, f64)> {
        let values = value.as_array()?;
        Some((values.first()?.as_f64()?, values.get(1)?.as_f64()?))
    }

    fn applescript_process_selector(process: &MacProcessInfo) -> String {
        format!("(first process whose unix id is {})", process.pid)
    }

    fn osascript(script: &str) -> Result<String, String> {
        let mut command = Command::new("osascript");
        for line in script.lines().filter(|line| !line.trim().is_empty()) {
            command.arg("-e").arg(line);
        }
        let output = command
            .output()
            .map_err(|err| format!("start osascript: {err}"))?;
        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
        } else {
            Err(format!(
                "osascript failed with {}: {}",
                output.status,
                String::from_utf8_lossy(&output.stderr).trim()
            ))
        }
    }

    #[cfg(target_os = "macos")]
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct MacPoint {
        x: f64,
        y: f64,
    }

    #[cfg(target_os = "macos")]
    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn CGEventCreateMouseEvent(
            source: *mut std::ffi::c_void,
            mouse_type: u32,
            mouse_cursor_position: MacPoint,
            mouse_button: u32,
        ) -> *mut std::ffi::c_void;
        fn CGEventCreateKeyboardEvent(
            source: *mut std::ffi::c_void,
            virtual_key: u16,
            key_down: bool,
        ) -> *mut std::ffi::c_void;
        fn CGEventSetFlags(event: *mut std::ffi::c_void, flags: u64);
        fn CGEventPost(tap: u32, event: *mut std::ffi::c_void);
        fn CFRelease(cf: *const std::ffi::c_void);
    }

    const MAC_EVENT_TAP_HID: u32 = 0;
    const MAC_EVENT_LEFT_MOUSE_DOWN: u32 = 1;
    const MAC_EVENT_LEFT_MOUSE_UP: u32 = 2;
    const MAC_EVENT_MOUSE_MOVED: u32 = 5;
    const MAC_MOUSE_BUTTON_LEFT: u32 = 0;

    #[cfg(target_os = "macos")]
    fn post_macos_mouse_event(kind: u32, x: f64, y: f64) {
        unsafe {
            let event = CGEventCreateMouseEvent(
                std::ptr::null_mut(),
                kind,
                MacPoint { x, y },
                MAC_MOUSE_BUTTON_LEFT,
            );
            assert!(!event.is_null(), "CGEventCreateMouseEvent returned null");
            CGEventPost(MAC_EVENT_TAP_HID, event);
            CFRelease(event);
        }
    }

    #[cfg(not(target_os = "macos"))]
    fn post_macos_mouse_event(_kind: u32, _x: f64, _y: f64) {
        panic!("macOS mouse events are unavailable on this platform");
    }

    #[cfg(target_os = "macos")]
    fn post_macos_key_event(key_code: u16, down: bool, flags: u32) {
        unsafe {
            let event = CGEventCreateKeyboardEvent(std::ptr::null_mut(), key_code, down);
            assert!(!event.is_null(), "CGEventCreateKeyboardEvent returned null");
            CGEventSetFlags(event, u64::from(flags));
            CGEventPost(MAC_EVENT_TAP_HID, event);
            CFRelease(event);
        }
    }

    #[cfg(not(target_os = "macos"))]
    fn post_macos_key_event(_key_code: u16, _down: bool, _flags: u32) {
        panic!("macOS key events are unavailable on this platform");
    }

    fn macos_mouse_move(x: f64, y: f64) {
        post_macos_mouse_event(MAC_EVENT_MOUSE_MOVED, x, y);
    }

    fn macos_mouse_down(x: f64, y: f64) {
        post_macos_mouse_event(MAC_EVENT_LEFT_MOUSE_DOWN, x, y);
    }

    fn macos_mouse_up(x: f64, y: f64) {
        post_macos_mouse_event(MAC_EVENT_LEFT_MOUSE_UP, x, y);
    }

    fn macos_key_down(key_code: u16) {
        post_macos_key_event(key_code, true, 0);
    }

    fn macos_key_up(key_code: u16) {
        post_macos_key_event(key_code, false, 0);
    }

    fn macos_key_chord(modifiers: &[u32], key_code: u16) {
        let flags = modifiers.iter().fold(0, |flags, modifier| flags | modifier);
        post_macos_key_event(key_code, true, flags);
        std::thread::sleep(Duration::from_millis(80));
        post_macos_key_event(key_code, false, flags);
    }

    fn program_exists(program: &str) -> bool {
        let Some(path) = std::env::var_os("PATH") else {
            return false;
        };
        program_exists_in_path(program, &path)
    }

    fn missing_programs_in_path<'a>(programs: &'a [&'a str], path: &OsStr) -> Vec<&'a str> {
        programs
            .iter()
            .copied()
            .filter(|program| !program_exists_in_path(program, path))
            .collect()
    }

    fn program_exists_in_path(program: &str, path: &OsStr) -> bool {
        std::env::split_paths(path).any(|dir| dir.join(program).is_file())
    }
}
