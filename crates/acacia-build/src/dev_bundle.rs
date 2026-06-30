use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

#[cfg(unix)]
use std::os::unix::process::ExitStatusExt;

use acacia_engine_packages::{
    editor_build_profile_root, editor_cargo_features_for_packages,
    feature_sync::resolve_editor_build_plan, managed_engine_package_defines,
};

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
pub fn cmd_build_bundle(args: Vec<String>) -> Result<(), String> {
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

impl CliBundleFeatures {
    fn cargo_feature_set(self) -> &'static str {
        match self {
            Self::Desktop => "full",
            Self::HeadlessBuild => "build",
        }
    }
}

fn cli_bundle_cargo_args(release: bool, bundle_features: CliBundleFeatures) -> Vec<String> {
    let mut args = vec![
        "build".to_string(),
        "-p".to_string(),
        "acacia-cli".to_string(),
        "--no-default-features".to_string(),
    ];
    if release {
        args.push("--release".to_string());
    }
    args.push("--features".to_string());
    args.push(bundle_features.cargo_feature_set().to_string());
    args
}

fn build_cli_bin(
    root: &Path,
    release: bool,
    bundle_features: CliBundleFeatures,
) -> Result<(), String> {
    let args = cli_bundle_cargo_args(release, bundle_features);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_bundle_options_default_to_desktop_full_debug() {
        let options = BuildBundleOptions::parse(Vec::new()).unwrap();

        assert!(!options.clean);
        assert!(!options.release);
        assert_eq!(options.engine_packages, "full");
        assert_eq!(options.bundle_profile, BundleProfile::Desktop);
        assert!(!options.help);
    }

    #[test]
    fn build_bundle_options_parse_headless_release_clean() {
        let options = BuildBundleOptions::parse(vec![
            "--bundle-profile=headless".to_string(),
            "--engine-packages".to_string(),
            "core".to_string(),
            "--release".to_string(),
            "--clean".to_string(),
        ])
        .unwrap();

        assert!(options.clean);
        assert!(options.release);
        assert_eq!(options.engine_packages, "core");
        assert_eq!(options.bundle_profile, BundleProfile::Headless);
        assert!(!options.help);
    }

    #[test]
    fn build_bundle_options_reject_unknown_profile() {
        let err =
            BuildBundleOptions::parse(vec!["--bundle-profile".to_string(), "mobile".to_string()])
                .unwrap_err();

        assert!(err.contains("unknown bundle profile"));
    }

    #[test]
    fn desktop_cli_bundle_uses_full_feature_set() {
        assert_eq!(
            cli_bundle_cargo_args(false, CliBundleFeatures::Desktop),
            vec![
                "build",
                "-p",
                "acacia-cli",
                "--no-default-features",
                "--features",
                "full"
            ]
        );
    }

    #[test]
    fn headless_cli_bundle_uses_build_only_feature_set() {
        assert_eq!(
            cli_bundle_cargo_args(true, CliBundleFeatures::HeadlessBuild),
            vec![
                "build",
                "-p",
                "acacia-cli",
                "--no-default-features",
                "--release",
                "--features",
                "build"
            ]
        );
    }
}
