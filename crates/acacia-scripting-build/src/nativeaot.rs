use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};

use crate::manifest::CSharpManifest;
use crate::{
    DotnetOutputError, DotnetSdk, DotnetSdkControl, DotnetSdkError, EngineBuildSettings, WHOLE_ENGINE,
    ensure_pinned_dotnet_sdk, lock_engine_output_root, msbuild_property_arg,
};

#[derive(Debug, thiserror::Error)]
pub enum NativeAotError {
    #[error(transparent)]
    Process(#[from] acacia_process_supervisor::ProcessRunError),
    #[error(
        "dotnet publish failed: exit code: {:?}\nstdout: {stdout}\nstderr: {stderr}",
        status.code()
    )]
    PublishNonZeroExit {
        status: ExitStatus,
        stdout: String,
        stderr: String,
    },
    #[error(
        "source generator build failed: exit code: {:?}\nstdout: {stdout}\nstderr: {stderr}",
        status.code()
    )]
    SourceGeneratorBuildNonZeroExit {
        status: ExitStatus,
        stdout: String,
        stderr: String,
    },
    #[error("output library not found at {0}")]
    OutputNotFound(String),
    #[error("project file not found at {0}")]
    ProjectNotFound(String),
    #[error("io error: {0}")]
    IO(#[from] std::io::Error),
    #[error(transparent)]
    DotnetSdk(#[from] DotnetSdkError),
    #[error(transparent)]
    Output(#[from] DotnetOutputError),
}

/// Builds a .NET project into a NativeAOT shared library.
pub struct NativeAotBuilder {
    project_path: PathBuf,
    output_dir: PathBuf,
    configuration: String,
    runtime_identifier: String,
    path_prepends: Vec<PathBuf>,
    msbuild_properties: Vec<(String, String)>,
    engine_output: EngineOutput,
    control: DotnetSdkControl,
    acacia_sdk_source: Option<(PathBuf, String)>,
}

/// The root a publish that compiles the engine writes it under.
struct EngineOutput {
    root: PathBuf,
    plain_root: PathBuf,
    arguments: Vec<String>,
}

impl NativeAotBuilder {
    /// A publish of `project_path`. The engine it compiles is the NativeAOT
    /// build for `package_defines`, written under its own root in
    /// `engine_output_root` (`acacia_paths::engine_output_root`); `build`
    /// holds that root's lock, and the plain root's for the source generator,
    /// while `dotnet` runs.
    pub fn new(project_path: impl Into<PathBuf>, engine_output_root: &Path, package_defines: &str) -> Self {
        let settings = native_aot_settings(package_defines);
        let root = settings.output_root(engine_output_root);
        let arguments = settings.msbuild_arguments(&root);
        Self {
            project_path: project_path.into(),
            output_dir: PathBuf::from("bin/nativeaot"),
            configuration: "Release".to_owned(),
            runtime_identifier: detect_rid(),
            path_prepends: Vec::new(),
            msbuild_properties: Vec::new(),
            engine_output: EngineOutput {
                root,
                plain_root: WHOLE_ENGINE.output_root(engine_output_root),
                arguments,
            },
            control: DotnetSdkControl::default(),
            acacia_sdk_source: None,
        }
    }

    /// Resolve `Acacia.Sdk` from `feed_dir` at `version` inside a private CLI home.
    pub fn acacia_sdk_source(mut self, feed_dir: impl Into<PathBuf>, version: impl Into<String>) -> Self {
        self.acacia_sdk_source = Some((feed_dir.into(), version.into()));
        self
    }

    pub fn control(mut self, control: DotnetSdkControl) -> Self {
        self.control = control;
        self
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

    fn resolved_project_path(&self) -> std::io::Result<PathBuf> {
        // NuGet rejects verbatim Windows project paths. Keep canonical paths
        // in ordinary form whenever they can name the same file.
        dunce::canonicalize(&self.project_path)
    }

    /// Build only if source files have changed since the last build.
    ///
    /// Returns the cached output path immediately when nothing has changed.
    pub fn build_incremental(&self) -> Result<PathBuf, NativeAotError> {
        self.control.check()?;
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
        self.control.check()?;
        if !self.project_path.exists() {
            return Err(NativeAotError::ProjectNotFound(self.project_path.display().to_string()));
        }
        let project_path = self.resolved_project_path()?;
        let mut dotnet = ensure_pinned_dotnet_sdk(&self.control)?;
        if let Some((feed_dir, version)) = &self.acacia_sdk_source {
            dotnet = dotnet.with_acacia_sdk_source(feed_dir, version)?;
        }
        self.publish(&dotnet, &project_path)
    }

    /// Publish `project_path` with `dotnet`, once its source generator is built.
    fn publish(&self, dotnet: &DotnetSdk, project_path: &Path) -> Result<PathBuf, NativeAotError> {
        let project_directory = if project_path.is_dir() {
            project_path
        } else {
            project_path.parent().ok_or_else(|| {
                NativeAotError::ProjectNotFound(format!("project has no owning directory: {}", project_path.display()))
            })?
        };
        let output_dir = if self.output_dir.is_absolute() {
            self.output_dir.clone()
        } else {
            std::env::current_dir()?.join(&self.output_dir)
        };

        ensure_source_generator_dll(project_path, dotnet, &self.control, &self.engine_output.plain_root)?;

        let mut command = dotnet.command_in(project_directory);
        command
            .arg("publish")
            .arg(project_path)
            .arg("-c")
            .arg(&self.configuration)
            .arg("-r")
            .arg(&self.runtime_identifier)
            .arg("-p:PublishAot=true")
            .arg("-o")
            .arg(&output_dir);
        // The AcaciaNativeAot flags activate NativeAOT library settings and
        // TrimmerRootAssembly in Acacia.Sdk for the user game and Acacia.Engine.
        command.args(&self.engine_output.arguments);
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
                command.arg(msbuild_property_arg(name, value));
            }
        }
        configure_nativeaot_env(
            &mut command,
            &self.runtime_identifier,
            &self.path_prepends,
            &self.control,
        )?;
        let _output_lock = lock_engine_output_root(&self.engine_output.root, self.control.deadline, &|| {
            self.control.canceled()
        })?;
        let output = acacia_process_supervisor::run_captured(
            &mut command,
            "publish NativeAOT scripts",
            self.control.deadline,
            &|| self.control.canceled(),
        )?;

        if !output.status.success() {
            return Err(NativeAotError::PublishNonZeroExit {
                status: output.status,
                stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
                stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            });
        }

        find_native_library(&self.output_dir, project_path, &self.runtime_identifier)
            .ok_or_else(|| NativeAotError::OutputNotFound(self.output_dir.display().to_string()))
    }
}

/// The engine a NativeAOT publish compiles: no editor, no browser.
fn native_aot_settings(package_defines: &str) -> EngineBuildSettings<'_> {
    EngineBuildSettings {
        package_defines,
        editor: false,
        browser: false,
        native_aot: true,
    }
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
    let stem = project_path.file_stem().and_then(|s| s.to_str()).unwrap_or("output");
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
    control: &DotnetSdkControl,
    plain_root: &Path,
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

    let _output_lock = lock_engine_output_root(plain_root, control.deadline, &|| control.canceled())?;
    let output = acacia_process_supervisor::run_captured(
        dotnet
            .command_in(generator_directory)
            .arg("build")
            .arg(&generator_project)
            .args(["-c", "Release", "--nologo", "-v", "quiet"]),
        "build NativeAOT source generator",
        control.deadline,
        &|| control.canceled(),
    )?;

    if output.status.success() {
        return Ok(());
    }

    Err(NativeAotError::SourceGeneratorBuildNonZeroExit {
        status: output.status,
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}

fn find_source_generator_project(project_path: &Path) -> Option<PathBuf> {
    let mut cursor = if project_path.is_file() {
        project_path.parent()?
    } else {
        project_path
    };

    loop {
        let sibling = cursor.join("SourceGenerator").join("Acacia.SourceGenerator.csproj");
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

fn configure_nativeaot_env(
    command: &mut Command,
    rid: &str,
    path_prepends: &[PathBuf],
    control: &DotnetSdkControl,
) -> Result<(), NativeAotError> {
    if !path_prepends.is_empty() {
        prepend_env_path(command, "PATH", path_prepends);
    }

    configure_host_lib_paths(command, rid, control)
}

/// Point ILC at the host openssl/brotli libraries.
///
/// The hints only help when ILC links for the host. A cross-compiled bionic
/// target links through the NDK clang's own sysroot, so feeding it host library
/// paths is at best noise.
#[cfg(target_os = "macos")]
fn configure_host_lib_paths(
    command: &mut Command,
    rid: &str,
    control: &DotnetSdkControl,
) -> Result<(), NativeAotError> {
    if rid.starts_with("linux-bionic") {
        return Ok(());
    }

    let dirs = macos_native_lib_dirs(control)?;
    if !dirs.is_empty() {
        prepend_env_path(command, "LIBRARY_PATH", &dirs);
    }
    Ok(())
}

/// Hosts other than macOS have no extra `LIBRARY_PATH` hints to offer ILC.
#[cfg(not(target_os = "macos"))]
fn configure_host_lib_paths(
    _command: &mut Command,
    _rid: &str,
    _control: &DotnetSdkControl,
) -> Result<(), NativeAotError> {
    Ok(())
}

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
    match command.get_envs().find(|(name, _)| *name == OsStr::new(key)) {
        Some((_, value)) => value.map(OsStr::to_os_string),
        None => std::env::var_os(key),
    }
}

#[cfg(target_os = "macos")]
fn macos_native_lib_dirs(control: &DotnetSdkControl) -> Result<Vec<PathBuf>, NativeAotError> {
    let mut dirs = Vec::new();

    for package in ["openssl", "libbrotlienc"] {
        if let Some(path) = pkg_config_lib_dir(package, control)? {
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

    Ok(dirs)
}

#[cfg(target_os = "macos")]
fn pkg_config_lib_dir(package: &str, control: &DotnetSdkControl) -> Result<Option<PathBuf>, NativeAotError> {
    let Some(executable) = acacia_fs::find_executable("pkg-config") else {
        return Ok(None);
    };
    let output = acacia_process_supervisor::run_captured(
        Command::new(executable).arg("--variable=libdir").arg(package),
        "resolve NativeAOT host library",
        control.deadline,
        &|| control.canceled(),
    )?;
    if !output.status.success() {
        return Ok(None);
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let path = PathBuf::from(text.trim());
    Ok(path.exists().then_some(path))
}

#[cfg(target_os = "macos")]
fn push_unique_path(paths: &mut Vec<PathBuf>, path: PathBuf) {
    if path.exists() && !paths.iter().any(|existing| existing == &path) {
        paths.push(path);
    }
}

#[cfg(test)]
#[path = "tests/nativeaot/mod.rs"]
mod tests;
