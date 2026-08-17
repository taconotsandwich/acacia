use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::manifest::CSharpManifest;
use crate::{ensure_pinned_dotnet_sdk, DotnetSdk, DotnetSdkError};

#[derive(Debug, thiserror::Error)]
pub enum NativeAotError {
    #[error("dotnet publish failed: {0}")]
    PublishFailed(String),
    #[error("source generator build failed: {0}")]
    SourceGeneratorBuildFailed(String),
    #[error("output library not found at {0}")]
    OutputNotFound(String),
    #[error("project file not found at {0}")]
    ProjectNotFound(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    DotnetSdk(#[from] DotnetSdkError),
}

/// Builds a .NET project into a NativeAOT shared library.
pub struct NativeAotBuilder {
    project_path: PathBuf,
    output_dir: PathBuf,
    configuration: String,
    runtime_identifier: String,
    path_prepends: Vec<PathBuf>,
    msbuild_properties: Vec<(String, String)>,
}

impl NativeAotBuilder {
    pub fn new(project_path: impl Into<PathBuf>) -> Self {
        Self {
            project_path: project_path.into(),
            output_dir: PathBuf::from("bin/nativeaot"),
            configuration: "Release".to_owned(),
            runtime_identifier: detect_rid(),
            path_prepends: Vec::new(),
            msbuild_properties: Vec::new(),
        }
    }

    pub fn output_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.output_dir = dir.into();
        self
    }

    pub fn configuration(mut self, config: impl Into<String>) -> Self {
        self.configuration = config.into();
        self
    }

    pub fn runtime_identifier(mut self, rid: impl Into<String>) -> Self {
        self.runtime_identifier = rid.into();
        self
    }

    /// Directories prepended to `PATH` for the `dotnet publish` invocation.
    /// Used to put the Android NDK's LLVM toolchain ahead of any host clang so
    /// ILC links the bionic target with the cross-compiler.
    pub fn prepend_path(mut self, dirs: Vec<PathBuf>) -> Self {
        self.path_prepends = dirs;
        self
    }

    pub fn msbuild_property(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.msbuild_properties.push((name.into(), value.into()));
        self
    }

    /// Build only if source files have changed since the last build.
    ///
    /// Returns the cached output path immediately when nothing has changed.
    pub fn build_incremental(&self) -> Result<PathBuf, NativeAotError> {
        let manifest = CSharpManifest::new(&self.project_path);
        if !manifest.is_stale().unwrap_or(true) {
            return Ok(self.output_dir.clone());
        }
        let result = self.build()?;
        manifest.save().ok();
        Ok(result)
    }

    /// Run `dotnet publish` with NativeAOT and return the path to the output shared library.
    pub fn build(&self) -> Result<PathBuf, NativeAotError> {
        if !self.project_path.exists() {
            return Err(NativeAotError::ProjectNotFound(
                self.project_path.display().to_string(),
            ));
        }
        let project_path = self.project_path.canonicalize()?;
        let project_directory = if project_path.is_dir() {
            project_path.as_path()
        } else {
            project_path.parent().ok_or_else(|| {
                NativeAotError::ProjectNotFound(format!(
                    "project has no owning directory: {}",
                    project_path.display()
                ))
            })?
        };
        let output_dir = if self.output_dir.is_absolute() {
            self.output_dir.clone()
        } else {
            std::env::current_dir()?.join(&self.output_dir)
        };

        let dotnet = ensure_pinned_dotnet_sdk()?;
        ensure_source_generator_dll(&project_path, &dotnet)?;

        let mut command = dotnet.command_in(project_directory);
        command
            .arg("publish")
            .arg(&project_path)
            .arg("-c")
            .arg(&self.configuration)
            .arg("-r")
            .arg(&self.runtime_identifier)
            .arg("-p:PublishAot=true")
            // Activate the AcaciaNativeAot-gated PropertyGroup/ItemGroup in the
            // injected Directory.Build.targets (NativeLib=Shared + TrimmerRootAssembly
            // for the user game and Acacia.Engine).
            .arg("-p:AcaciaNativeAot=true")
            .arg("-p:AcaciaUsePrebuiltSourceGenerator=true")
            .arg("-o")
            .arg(&output_dir);
        if self.runtime_identifier.starts_with("linux-bionic") {
            // Raw-bionic NativeAOT (Android): the RID is not a first-class
            // publish target, so suppress the unsupported-RID hard error and
            // resolve the AOT compiler from the runtime pack rather than
            // building it from a source-built runtime we do not have.
            command
                .arg("-p:DisableUnsupportedError=true")
                .arg("-p:PublishAotUsingRuntimePack=true");
        }
        for (name, value) in &self.msbuild_properties {
            if !value.is_empty() {
                command.arg(format!(
                    "-p:{name}={}",
                    msbuild_escape_property_value(value)
                ));
            }
        }
        configure_nativeaot_env(&mut command, &self.runtime_identifier, &self.path_prepends);
        let output = command.output()?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let stdout = String::from_utf8_lossy(&output.stdout);
            return Err(NativeAotError::PublishFailed(format!(
                "exit code: {:?}\nstdout: {}\nstderr: {}",
                output.status.code(),
                stdout,
                stderr,
            )));
        }

        find_native_library(&self.output_dir, &project_path, &self.runtime_identifier)
            .ok_or_else(|| NativeAotError::OutputNotFound(self.output_dir.display().to_string()))
    }
}

fn msbuild_escape_property_value(value: &str) -> String {
    value.replace('%', "%25").replace(';', "%3B")
}

/// Detect the runtime identifier for the current platform.
fn detect_rid() -> String {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        "osx-arm64".to_owned()
    }
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        "osx-x64".to_owned()
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        "linux-x64".to_owned()
    }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        "linux-arm64".to_owned()
    }
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        "win-x64".to_owned()
    }
    #[cfg(not(any(
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "macos", target_arch = "x86_64"),
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "linux", target_arch = "aarch64"),
        all(target_os = "windows", target_arch = "x86_64"),
    )))]
    {
        "unknown".to_owned()
    }
}

fn native_lib_name_candidates(project_path: &Path, rid: &str) -> Vec<String> {
    let stem = project_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("output");
    let assembly_name = read_assembly_name(project_path).unwrap_or_else(|| stem.to_string());
    let extension = native_lib_extension(rid);

    vec![
        format!("{assembly_name}.{extension}"),
        format!("lib{assembly_name}.{extension}"),
        format!("{stem}.{extension}"),
        format!("lib{stem}.{extension}"),
    ]
}

/// The library extension produced by NativeAOT for a given *target* RID.
///
/// This is keyed on the publish target, not the host OS: cross-compiling for
/// Android (`linux-bionic-arm64`) from macOS still emits a `.so`, so a
/// host-`cfg` choice would look for the wrong file. iOS is special: it builds a
/// static archive (`NativeLib=Static`) that Xcode links into the app, so its
/// RIDs emit a `.a` regardless of the host OS.
fn native_lib_extension(rid: &str) -> &'static str {
    if rid.starts_with("ios") {
        // iOS uses NativeLib=Static -> a managed object archive, not a dylib.
        "a"
    } else if rid.starts_with("win") {
        "dll"
    } else if rid.starts_with("osx") || rid.starts_with("maccatalyst") {
        "dylib"
    } else {
        // linux, linux-bionic (Android), and other ELF Unix targets.
        "so"
    }
}

fn read_assembly_name(project_path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(project_path).ok()?;
    let start = text.find("<AssemblyName>")? + "<AssemblyName>".len();
    let end = text[start..].find("</AssemblyName>")? + start;
    let value = text[start..end].trim();
    (!value.is_empty()).then(|| value.to_string())
}

fn find_native_library(output_dir: &Path, project_path: &Path, rid: &str) -> Option<PathBuf> {
    for name in native_lib_name_candidates(project_path, rid) {
        let path = output_dir.join(name);
        if path.exists() {
            return Some(path);
        }
    }

    let extension = native_lib_extension(rid);
    let mut candidates = Vec::new();
    for entry in std::fs::read_dir(output_dir).ok()? {
        let path = entry.ok()?.path();
        if path
            .extension()
            .and_then(|value| value.to_str())
            .is_some_and(|value| value == extension)
        {
            candidates.push(path);
        }
    }
    candidates.sort();
    (candidates.len() == 1).then(|| candidates.remove(0))
}

fn ensure_source_generator_dll(
    project_path: &Path,
    dotnet: &DotnetSdk,
) -> Result<(), NativeAotError> {
    let Some(generator_project) = find_source_generator_project(project_path) else {
        return Ok(());
    };
    let generator_directory = generator_project.parent().ok_or_else(|| {
        NativeAotError::ProjectNotFound(format!(
            "source generator has no owning directory: {}",
            generator_project.display()
        ))
    })?;

    let output = dotnet
        .command_in(generator_directory)
        .arg("build")
        .arg(&generator_project)
        .arg("-c")
        .arg("Release")
        .arg("--nologo")
        .arg("-v")
        .arg("quiet")
        .output()?;

    if output.status.success() {
        return Ok(());
    }

    Err(NativeAotError::SourceGeneratorBuildFailed(format!(
        "exit code: {:?}\nstdout: {}\nstderr: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    )))
}

fn find_source_generator_project(project_path: &Path) -> Option<PathBuf> {
    let mut cursor = if project_path.is_file() {
        project_path.parent()?
    } else {
        project_path
    };

    loop {
        let sibling = cursor
            .join("SourceGenerator")
            .join("Acacia.SourceGenerator.csproj");
        if sibling.exists() {
            return Some(sibling);
        }

        let workspace = cursor
            .join("dotnet")
            .join("Acacia")
            .join("SourceGenerator")
            .join("Acacia.SourceGenerator.csproj");
        if workspace.exists() {
            return Some(workspace);
        }

        cursor = cursor.parent()?;
    }
}

fn configure_nativeaot_env(command: &mut Command, rid: &str, path_prepends: &[PathBuf]) {
    if !path_prepends.is_empty() {
        prepend_env_path(command, "PATH", path_prepends);
    }

    configure_host_lib_paths(command, rid);
}

/// Point ILC at the host openssl/brotli libraries.
///
/// The hints only help when ILC links for the host. A cross-compiled bionic
/// target links through the NDK clang's own sysroot, so feeding it host library
/// paths is at best noise.
#[cfg(target_os = "macos")]
fn configure_host_lib_paths(command: &mut Command, rid: &str) {
    if rid.starts_with("linux-bionic") {
        return;
    }

    let dirs = macos_native_lib_dirs();
    if !dirs.is_empty() {
        prepend_env_path(command, "LIBRARY_PATH", &dirs);
    }
}

/// Hosts other than macOS have no extra `LIBRARY_PATH` hints to offer ILC.
#[cfg(not(target_os = "macos"))]
fn configure_host_lib_paths(_command: &mut Command, _rid: &str) {}

/// Prepend `dirs` to a `PATH`-style environment variable for `command`,
/// preserving an explicit command value before consulting the inherited value.
fn prepend_env_path(command: &mut Command, key: &str, dirs: &[PathBuf]) {
    let mut values: Vec<PathBuf> = dirs.to_vec();
    if let Some(existing) = command_env_or_inherited(command, key) {
        values.extend(std::env::split_paths(&existing));
    }
    if let Ok(joined) = std::env::join_paths(values) {
        command.env(key, joined);
    }
}

fn command_env_or_inherited(command: &Command, key: &str) -> Option<OsString> {
    match command
        .get_envs()
        .find(|(name, _)| *name == OsStr::new(key))
    {
        Some((_, value)) => value.map(OsStr::to_os_string),
        None => std::env::var_os(key),
    }
}

#[cfg(target_os = "macos")]
fn macos_native_lib_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();

    for package in ["openssl", "libbrotlienc"] {
        if let Some(path) = pkg_config_lib_dir(package) {
            push_unique_path(&mut dirs, path);
        }
    }

    for path in [
        "/opt/homebrew/opt/openssl/lib",
        "/opt/homebrew/opt/openssl@3/lib",
        "/opt/homebrew/opt/brotli/lib",
        "/usr/local/opt/openssl/lib",
        "/usr/local/opt/openssl@3/lib",
        "/usr/local/opt/brotli/lib",
    ] {
        push_unique_path(&mut dirs, PathBuf::from(path));
    }

    dirs
}

#[cfg(target_os = "macos")]
fn pkg_config_lib_dir(package: &str) -> Option<PathBuf> {
    let output = Command::new("pkg-config")
        .arg("--variable=libdir")
        .arg(package)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }

    let text = String::from_utf8_lossy(&output.stdout);
    let path = PathBuf::from(text.trim());
    path.exists().then_some(path)
}

#[cfg(target_os = "macos")]
fn push_unique_path(paths: &mut Vec<PathBuf>, path: PathBuf) {
    if path.exists() && !paths.iter().any(|existing| existing == &path) {
        paths.push(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect_rid_is_not_unknown() {
        let rid = detect_rid();
        assert_ne!(rid, "unknown", "RID should be detected on this platform");
    }

    #[test]
    fn native_lib_name_from_csproj() {
        let path = Path::new("Acacia.Engine.csproj");
        assert!(native_lib_name_candidates(path, "osx-arm64")
            .contains(&"libAcacia.Engine.dylib".to_string()));
        assert!(native_lib_name_candidates(path, "linux-x64")
            .contains(&"libAcacia.Engine.so".to_string()));
    }

    #[test]
    fn native_lib_extension_keys_on_target_not_host() {
        // The Android cross-compile (bionic) emits an ELF `.so` even from a
        // macOS or Windows host.
        assert_eq!(native_lib_extension("linux-bionic-arm64"), "so");
        assert_eq!(native_lib_extension("linux-x64"), "so");
        assert_eq!(native_lib_extension("osx-arm64"), "dylib");
        // iOS publishes a static archive (NativeLib=Static), not a dylib.
        assert_eq!(native_lib_extension("ios-arm64"), "a");
        assert_eq!(native_lib_extension("win-x64"), "dll");
    }

    #[test]
    fn native_lib_name_for_ios_is_static_archive() {
        let path = Path::new("GameAssembly.csproj");
        for rid in ["ios-arm64", "iossimulator-arm64"] {
            let names = native_lib_name_candidates(path, rid);
            assert!(
                names.contains(&"GameAssembly.a".to_string()),
                "expected GameAssembly.a for {rid}, got {names:?}"
            );
        }
        assert_eq!(native_lib_extension("iossimulator-arm64"), "a");
    }

    #[test]
    fn builder_project_not_found() {
        let builder = NativeAotBuilder::new("/nonexistent/project.csproj");
        let result = builder.build();
        assert!(matches!(
            result.unwrap_err(),
            NativeAotError::ProjectNotFound(_)
        ));
    }

    #[test]
    fn builder_configuration() {
        let builder = NativeAotBuilder::new("test.csproj")
            .configuration("Debug")
            .runtime_identifier("osx-arm64")
            .output_dir("/tmp/out");
        assert_eq!(builder.configuration, "Debug");
        assert_eq!(builder.runtime_identifier, "osx-arm64");
    }

    #[test]
    fn build_incremental_skips_when_not_stale() {
        let tmp = tempfile::tempdir().unwrap();
        let project_dir = tmp.path();

        let manifest = CSharpManifest::new(project_dir);
        manifest.save().unwrap();

        let expected_output = project_dir.join("out");
        let builder = NativeAotBuilder::new(project_dir).output_dir(&expected_output);

        let result = builder.build_incremental().unwrap();
        assert_eq!(result, expected_output);
    }

    #[test]
    fn nativeaot_path_prepends_preserve_the_private_command_path() {
        let private = PathBuf::from("private-dotnet-root");
        let ndk = PathBuf::from("android-ndk-bin");
        let mut command = Command::new("unused");
        command.env("PATH", std::env::join_paths([&private]).unwrap());

        prepend_env_path(&mut command, "PATH", std::slice::from_ref(&ndk));

        let configured = command
            .get_envs()
            .find(|(name, _)| *name == OsStr::new("PATH"))
            .and_then(|(_, value)| value)
            .expect("PATH remains explicitly configured");
        assert_eq!(
            std::env::split_paths(configured).collect::<Vec<_>>(),
            [ndk, private]
        );
    }
}
