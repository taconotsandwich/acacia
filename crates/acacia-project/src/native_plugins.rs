use std::{
    ffi::OsString,
    fs::{File, OpenOptions},
    path::{Path, PathBuf},
    process::Command,
};

use acacia_asset::{RuntimeRole, Sha256Digest};

use crate::manifest::{NativePluginDep, NativePluginSource, ProjectKind, ProjectManifest};

mod cargo_graph;
pub mod editor_image;
pub mod editor_native;
mod engine_dependencies;
pub mod engine_snapshot;
mod engine_source;
mod host_artifact;
mod image_manifest;
pub mod image_store;
pub mod play_image;
mod runtime_build;
mod shared_build;

pub use engine_source::{EngineSource, EngineSourceError};
pub use host_artifact::prepare_host_importer_artifacts;
pub use runtime_build::{build_plugin_library, build_runtime_plugins};
pub use shared_build::{SharedBuildDir, directory as shared_build_directory};

#[cfg(test)]
use host_artifact::importer_command;

/// The target this process was built for, whose built plugin libraries it loads.
pub const TARGET_TRIPLE: &str = env!("ACACIA_PROJECT_TARGET");

/// The crate that holds the script API. A plugin links the script API when
/// it depends on this crate, or on [`FACADE`] with [`FACADE_SCRIPT_FEATURE`]
/// turned on by the plugin itself.
const SCRIPT_API: &str = "acacia-script-rs";

/// The one engine crate a plugin names.
const FACADE: &str = "acacia";

/// The facade feature that turns on the script API; without it, a crate that
/// names the facade links no script API and loads as a library.
const FACADE_SCRIPT_FEATURE: &str = "script";

/// The sources of a plugin crate whose `build.rs` compiles C, C++, Objective-C
/// or Swift.
pub const NATIVE_SOURCE_EXTENSIONS: [&str; 10] = ["c", "cc", "cpp", "cxx", "h", "hh", "hpp", "m", "mm", "swift"];

/// A `[native_plugins]` crate as the project and its own `Cargo.toml` declare
/// it. Where the crate sits in a Cargo workspace is not known yet.
#[derive(Clone, Debug)]
pub struct DeclaredNativePlugin {
    pub key: String,
    pub package_name: String,
    pub library_name: String,
    pub crate_dir: PathBuf,
    pub cargo_manifest: toml::Value,
    pub features: crate::native_plugin_features::NativePluginFeatures,
}

impl DeclaredNativePlugin {
    pub fn configure_build(&self, command: &mut Command, role: RuntimeRole) {
        configure_native_plugin_build(command, &self.cargo_manifest, &self.features, role);
    }

    pub fn declares_test_feature(&self) -> bool {
        self.cargo_manifest
            .get("features")
            .and_then(toml::Value::as_table)
            .is_some_and(|features| features.contains_key("acacia-tests"))
    }

    pub fn declares_cdylib(&self) -> bool {
        self.cargo_manifest
            .get("lib")
            .and_then(|library| library.get("crate-type"))
            .and_then(toml::Value::as_array)
            .is_some_and(|crate_types| {
                crate_types
                    .iter()
                    .any(|crate_type| crate_type.as_str() == Some("cdylib"))
            })
    }
}

/// A declared plugin after `cargo metadata` and `cargo tree` placed it in its
/// workspace.
#[derive(Clone, Debug)]
pub struct ResolvedNativePlugin {
    pub declared: DeclaredNativePlugin,
    /// The role the plugin was resolved for, whose process loads its library.
    pub role: RuntimeRole,
    pub workspace_root: PathBuf,
    /// Where Cargo writes this crate's build output: the workspace target
    /// directory, as `CARGO_TARGET_DIR` and `build.target-dir` set it.
    pub target_directory: PathBuf,
    /// Whether this crate's resolved dependencies name the script API:
    /// `acacia-script-rs`, or `acacia` with the `script` feature this crate
    /// turns on itself, not one another crate in its graph turns on. That
    /// makes Play link the crate statically, and says nothing else: the crate
    /// may declare no scripts, and it may also export C functions.
    pub links_script_api: bool,
    /// The engine source this tool builds against, spelled as the crates of
    /// this plugin's workspace spell it. A crate that links the plugin names
    /// its engine crates under this root, so that Cargo sees one engine.
    pub engine_root: PathBuf,
}

impl ResolvedNativePlugin {
    /// The Cargo target directory of [`Self::dylib_path`]. A server's sits
    /// inside the client's, so that a build for one role never replaces the
    /// library of the other.
    fn library_target_directory(&self) -> PathBuf {
        match self.role {
            RuntimeRole::Client => self.target_directory.clone(),
            RuntimeRole::Server => self.target_directory.join("acacia-server"),
        }
    }

    /// The dev-profile dynamic library `cargo build` leaves for this plugin
    /// and its role. Every lookup and every check of the built library goes
    /// through here.
    pub fn dylib_path(&self) -> PathBuf {
        self.library_target_directory()
            .join("debug")
            .join(acacia_dylib::dylib_filename(&self.declared.library_name))
    }

    /// Explicit test builds also link crates whose script API is optional.
    /// This does not change the resolved ordinary gameplay graph.
    pub fn needs_script_host(&self, project_tests: bool) -> bool {
        self.links_script_api || (project_tests && self.declared.declares_test_feature())
    }
}

/// A plugin the project ships built: its library for one target, checked.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PrebuiltNativePlugin {
    pub key: String,
    pub path: PathBuf,
    pub importers: bool,
    pub editor: bool,
}

/// Sets `ACACIA_SERVER` on a Cargo command that builds for the server
/// runtime and removes it otherwise, so the caller's environment never
/// decides the role. Every Rust build of project or engine code for a role
/// goes through here.
pub fn apply_runtime_role(command: &mut Command, role: RuntimeRole) {
    command.env_remove("ACACIA_SERVER");
    if role.is_server() {
        command.env("ACACIA_SERVER", "1");
    }
}

pub fn configure_native_plugin_build(
    command: &mut Command,
    cargo_manifest: &toml::Value,
    features: &crate::native_plugin_features::NativePluginFeatures,
    role: RuntimeRole,
) {
    apply_runtime_role(command, role);

    let server_feature = role.is_server()
        && cargo_manifest
            .get("features")
            .and_then(toml::Value::as_table)
            .is_some_and(|features| features.contains_key("server"));
    features.selected(server_feature, false).configure(command);
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HostPluginArtifact {
    pub key: String,
    pub package_name: String,
    pub path: PathBuf,
    pub library_sha256: Sha256Digest,
}

#[derive(Debug, thiserror::Error)]
pub enum NativePluginError {
    #[error(transparent)]
    Process(#[from] acacia_process_supervisor::ProcessRunError),
    #[error("select engine Rust toolchain: {0}")]
    Toolchain(#[from] acacia_engine_identity::toolchain::ToolchainError),
    #[error("native plugin '{plugin}': failed to resolve script dependencies: {message}")]
    ScriptDependencies { plugin: String, message: String },
    #[error(
        "native plugin key '{key}' is invalid; keys must start with an ASCII letter or digit and contain only ASCII letters, digits, '.', '-', or '_'"
    )]
    InvalidKey { key: String },

    #[error("native plugin key '{key}' is reserved for an engine managed import; choose a different project key")]
    ReservedImportName { key: String },

    #[error("failed to resolve project directory {path}: {source}")]
    ResolveProjectDirectory { path: PathBuf, source: std::io::Error },

    #[error("native plugin '{plugin}': failed to resolve crate directory {path}: {source}")]
    ResolvePluginDirectory {
        plugin: String,
        path: PathBuf,
        source: std::io::Error,
    },

    #[error("native plugin '{plugin}': failed to read {path}: {source}")]
    ReadManifest {
        plugin: String,
        path: PathBuf,
        source: std::io::Error,
    },

    #[error("native plugin '{plugin}': failed to parse {path}: {source}")]
    ParseManifest {
        plugin: String,
        path: PathBuf,
        source: Box<toml::de::Error>,
    },

    #[error("native plugin '{plugin}': {path} is missing [package].name")]
    MissingPackageName { plugin: String, path: PathBuf },

    #[error("rustc failed while determining the host target: {message}")]
    RustcFailed { message: String },

    #[error("rustc did not report a host target")]
    MissingHostTarget,

    #[error("host target '{target}' does not support native plugin libraries")]
    UnsupportedHostTarget { target: String },

    #[error("native plugin '{plugin}': failed to prepare build directory {path}: {source}")]
    PrepareBuildDirectory {
        plugin: String,
        path: PathBuf,
        source: std::io::Error,
    },

    #[error("native plugin '{plugin}': failed to open build lock {path}: {source}")]
    OpenBuildLock {
        plugin: String,
        path: PathBuf,
        source: std::io::Error,
    },

    #[error("native plugin '{plugin}': failed to lock host build at {path}: {source}")]
    LockBuild {
        plugin: String,
        path: PathBuf,
        source: std::io::Error,
    },

    #[error("native plugin '{plugin}': {source}")]
    SharedBuild {
        plugin: String,
        source: Box<play_image::PlayImageBuildError>,
    },

    #[error("native plugin '{plugin}': failed to run cargo: {source}")]
    CargoUnavailable { plugin: String, source: std::io::Error },

    #[error("native plugin '{plugin}' failed to build for the host:\n{message}")]
    BuildFailed { plugin: String, message: String },

    #[error("native plugin '{plugin}': build cancelled")]
    BuildCancelled { plugin: String },

    #[error("native plugin '{plugin}': expected host dynamic library at {path} after cargo build")]
    MissingArtifact { plugin: String, path: PathBuf },

    #[error("native plugin '{plugin}' is marked as an importer but {path} [lib].crate-type does not include 'cdylib'")]
    MissingImporterCdylib { plugin: String, path: PathBuf },

    #[error("native plugin '{plugin}' is marked for the editor but {path} [lib].crate-type does not include 'cdylib'")]
    MissingEditorCdylib { plugin: String, path: PathBuf },

    #[error("failed to publish the editor's native plugins to {path}: {message}")]
    PublishEditorImage { path: PathBuf, message: String },

    #[error("native plugin '{plugin}': failed to snapshot host artifact {path}: {source}")]
    SnapshotArtifact {
        plugin: String,
        path: PathBuf,
        source: std::io::Error,
    },

    #[error("native plugin '{plugin}': {source}")]
    UnsupportedImporterDependencies {
        plugin: String,
        source: acacia_dylib::importer_dependencies::ImporterDependencyError,
    },

    #[error("native plugin '{plugin}' lists no library for {target} in its `library` table")]
    MissingPrebuiltLibrary { plugin: String, target: String },

    #[error("native plugin '{plugin}': {source}")]
    InvalidPrebuiltLibrary {
        plugin: String,
        source: Box<acacia_dylib::prebuilt_library::PrebuiltLibraryError>,
    },

    #[error(
        "native plugin '{plugin}': content-addressed host artifact {path} has digest {actual}, expected {expected}"
    )]
    SnapshotDigestMismatch {
        plugin: String,
        path: PathBuf,
        expected: Sha256Digest,
        actual: Sha256Digest,
    },

    #[error(
        "native plugin '{plugin}': {manifest} depends on engine crate '{dependency}', which is internal to the \
         engine and can change or disappear in any engine update; {replacement}"
    )]
    InternalEngineDependency {
        plugin: String,
        manifest: PathBuf,
        dependency: String,
        /// What the project can name in its place, or that nothing public is.
        replacement: String,
    },
}

pub fn resolve_native_plugins(
    project_dir: &Path,
    manifest: &ProjectManifest,
    deadline: Option<std::time::Instant>,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<Vec<ResolvedNativePlugin>, NativePluginError> {
    resolve_host_native_plugins(project_dir, manifest, RuntimeRole::Client, deadline, should_cancel)
}

/// The project's plugin crates for this host and one role. A project without
/// one starts no process.
fn resolve_host_native_plugins(
    project_dir: &Path,
    manifest: &ProjectManifest,
    role: RuntimeRole,
    deadline: Option<std::time::Instant>,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<Vec<ResolvedNativePlugin>, NativePluginError> {
    acacia_process_supervisor::check_cancellation("resolve native scripts", deadline, should_cancel)?;
    if !manifest
        .native_plugins
        .values()
        .any(|plugin| plugin.crate_path().is_some())
    {
        return Ok(Vec::new());
    }
    resolve_native_plugins_for_target(
        project_dir,
        manifest,
        &rustc_host_target(deadline, should_cancel)?,
        role,
        deadline,
        should_cancel,
    )
}

pub fn resolve_native_plugins_for_target(
    project_dir: &Path,
    manifest: &ProjectManifest,
    target: &str,
    role: RuntimeRole,
    deadline: Option<std::time::Instant>,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<Vec<ResolvedNativePlugin>, NativePluginError> {
    acacia_process_supervisor::check_cancellation("resolve native script graph", deadline, should_cancel)?;
    let project_dir = resolve_project_dir(project_dir)?;
    declared_native_plugins(&project_dir, manifest, |_| true)?
        .into_iter()
        .map(|declared| {
            let graph = cargo_graph::resolve(&project_dir, &declared, target, role, deadline, should_cancel)?;
            Ok(ResolvedNativePlugin {
                declared,
                role,
                workspace_root: graph.workspace_root.into_std_path_buf(),
                target_directory: graph.target_directory.into_std_path_buf(),
                links_script_api: graph.scripts,
                engine_root: graph.engine_root,
            })
        })
        .collect()
}

/// Whether the plugin crate at `crate_path` names the script API in its own
/// Cargo manifest, read without running Cargo: `acacia-script-rs`, or `acacia`
/// with its `script` feature, on the dependency, on the project workspace's
/// entry it inherits, or through a feature of the crate's own. `#[script]`
/// expands to paths through the script API, so a crate that names neither
/// declares no scripts. `None` when the manifest cannot be read or parsed, or
/// inherits a dependency the project workspace's manifest does not declare.
pub fn crate_names_script_api(project_dir: &Path, crate_path: &str) -> Option<bool> {
    let text = std::fs::read_to_string(project_dir.join(crate_path).join("Cargo.toml")).ok()?;
    let manifest = toml::from_str::<toml::Value>(&text).ok()?;
    let targets = manifest.get("target").and_then(toml::Value::as_table);
    let tables = std::iter::once(manifest.get("dependencies"))
        .chain(
            targets
                .into_iter()
                .flat_map(|targets| targets.values().map(|target| target.get("dependencies"))),
        )
        .flatten()
        .filter_map(toml::Value::as_table);
    let names_script_feature = |features: Option<&toml::Value>, prefix: &str| {
        features.and_then(toml::Value::as_array).is_some_and(|features| {
            features
                .iter()
                .filter_map(toml::Value::as_str)
                .any(|feature| feature.strip_prefix(prefix) == Some(FACADE_SCRIPT_FEATURE))
        })
    };
    let mut workspace = None;
    let mut facade_keys = Vec::new();
    for (name, dependency) in tables.flatten() {
        // An inherited dependency takes its package and features from the
        // workspace's entry, and may add features of its own.
        let declared = if dependency.get("workspace").and_then(toml::Value::as_bool) == Some(true) {
            let workspace = workspace.get_or_insert_with(|| crate::cargo_workspace::load(project_dir).ok());
            workspace
                .as_ref()?
                .get("workspace")?
                .get("dependencies")?
                .get(name.as_str())?
        } else {
            dependency
        };
        let package = declared.get("package").and_then(toml::Value::as_str).unwrap_or(name);
        let script =
            names_script_feature(declared.get("features"), "") || names_script_feature(dependency.get("features"), "");
        if package == SCRIPT_API || (package == FACADE && script) {
            return Some(true);
        }
        if package == FACADE {
            facade_keys.push(name.as_str());
        }
    }
    let features = manifest.get("features").and_then(toml::Value::as_table);
    Some(facade_keys.into_iter().any(|key| {
        features.is_some_and(|features| {
            features.values().any(|entries| {
                names_script_feature(Some(entries), &format!("{key}/"))
                    || names_script_feature(Some(entries), &format!("{key}?/"))
            })
        })
    }))
}

/// The selected plugins the engine builds from crates. Built libraries are
/// [`prebuilt_native_plugins`]. A runtime project's plugin crates name no
/// engine crate but `acacia`, whatever their kind: see
/// [`engine_dependencies::check`].
fn declared_native_plugins(
    project_dir: &Path,
    manifest: &ProjectManifest,
    select: impl Fn(&NativePluginDep) -> bool,
) -> Result<Vec<DeclaredNativePlugin>, NativePluginError> {
    let mut entries = manifest
        .native_plugins
        .iter()
        .filter(|(_, dependency)| select(dependency))
        .filter_map(|(key, dependency)| match &dependency.source {
            NativePluginSource::Crate { path, features } => Some((key, path, features)),
            NativePluginSource::Library(_) => None,
        })
        .collect::<Vec<_>>();
    entries.sort_by_key(|&(name, ..)| name);
    let engine_root = acacia_paths::engine_source_root();

    entries
        .into_iter()
        .map(|(key, path, features)| {
            validate_plugin_key(key)?;
            let crate_dir_path = project_dir.join(path);
            let crate_dir =
                std::fs::canonicalize(&crate_dir_path).map_err(|source| NativePluginError::ResolvePluginDirectory {
                    plugin: key.clone(),
                    path: crate_dir_path,
                    source,
                })?;
            let manifest_path = crate_dir.join("Cargo.toml");
            let manifest_text =
                std::fs::read_to_string(&manifest_path).map_err(|source| NativePluginError::ReadManifest {
                    plugin: key.clone(),
                    path: manifest_path.clone(),
                    source,
                })?;
            let cargo_manifest =
                toml::from_str::<toml::Value>(&manifest_text).map_err(|source| NativePluginError::ParseManifest {
                    plugin: key.clone(),
                    path: manifest_path.clone(),
                    source: Box::new(source),
                })?;
            let package_name = cargo_manifest
                .get("package")
                .and_then(|package| package.get("name"))
                .and_then(toml::Value::as_str)
                .ok_or_else(|| NativePluginError::MissingPackageName {
                    plugin: key.clone(),
                    path: manifest_path,
                })?
                .to_string();
            if manifest.project.kind != ProjectKind::Tool {
                engine_dependencies::check(
                    &engine_dependencies::PluginCrate {
                        key,
                        crate_dir: &crate_dir,
                        cargo_manifest: &cargo_manifest,
                        features: &features.features,
                    },
                    &engine_root,
                )?;
            }
            let library_name = cargo_manifest
                .get("lib")
                .and_then(|library| library.get("name"))
                .and_then(toml::Value::as_str)
                .map(str::to_owned)
                .unwrap_or_else(|| package_name.replace('-', "_"));
            Ok(DeclaredNativePlugin {
                key: key.clone(),
                package_name,
                library_name,
                crate_dir,
                cargo_manifest,
                features: features.clone(),
            })
        })
        .collect()
}

/// The selected plugins the project ships built, each as its library for
/// `target`, checked to be one the loader can use there.
pub fn prebuilt_native_plugins(
    project_dir: &Path,
    manifest: &ProjectManifest,
    target: &str,
    select: impl Fn(&NativePluginDep) -> bool,
) -> Result<Vec<PrebuiltNativePlugin>, NativePluginError> {
    let mut entries = manifest
        .native_plugins
        .iter()
        .filter(|(_, plugin)| select(plugin))
        .filter_map(|(key, plugin)| match &plugin.source {
            NativePluginSource::Library(libraries) => Some((key, plugin, libraries)),
            NativePluginSource::Crate { .. } => None,
        })
        .collect::<Vec<_>>();
    if entries.is_empty() {
        return Ok(Vec::new());
    }
    entries.sort_by_key(|&(key, ..)| key);
    let project_dir = resolve_project_dir(project_dir)?;
    entries
        .into_iter()
        .map(|(key, plugin, libraries)| {
            validate_plugin_key(key)?;
            let library = libraries
                .get(target)
                .ok_or_else(|| NativePluginError::MissingPrebuiltLibrary {
                    plugin: key.clone(),
                    target: target.to_owned(),
                })?;
            let path = project_dir.join(library.replace('\\', "/"));
            acacia_dylib::prebuilt_library::validate_prebuilt_library(&path, target, key).map_err(|source| {
                NativePluginError::InvalidPrebuiltLibrary {
                    plugin: key.clone(),
                    source: Box::new(source),
                }
            })?;
            Ok(PrebuiltNativePlugin {
                key: key.clone(),
                path,
                importers: plugin.importers,
                editor: plugin.editor,
            })
        })
        .collect()
}

fn resolve_project_dir(project_dir: &Path) -> Result<PathBuf, NativePluginError> {
    std::fs::canonicalize(project_dir).map_err(|source| NativePluginError::ResolveProjectDirectory {
        path: project_dir.to_path_buf(),
        source,
    })
}

fn validate_plugin_key(key: &str) -> Result<(), NativePluginError> {
    if acacia_dylib::is_engine_import_name(key) {
        return Err(NativePluginError::ReservedImportName { key: key.to_string() });
    }
    let mut chars = key.chars();
    let valid_start = chars.next().is_some_and(|value| value.is_ascii_alphanumeric());
    let valid_rest = chars.all(|value| value.is_ascii_alphanumeric() || matches!(value, '.' | '-' | '_'));
    if valid_start && valid_rest {
        Ok(())
    } else {
        Err(NativePluginError::InvalidKey { key: key.to_string() })
    }
}

fn open_build_lock(plugin: &str, path: &Path) -> Result<File, NativePluginError> {
    OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)
        .map_err(|source| NativePluginError::OpenBuildLock {
            plugin: plugin.to_string(),
            path: path.to_path_buf(),
            source,
        })
}

fn rustc_host_target(
    deadline: Option<std::time::Instant>,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<String, NativePluginError> {
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| OsString::from("rustc"));
    let output = acacia_process_supervisor::run_captured(
        Command::new(rustc).arg("-vV"),
        "resolve Rust host target",
        deadline,
        should_cancel,
    )?;
    if !output.status.success() {
        return Err(NativePluginError::RustcFailed {
            message: String::from_utf8_lossy(&output.stderr).trim().to_string(),
        });
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .find_map(|line| line.strip_prefix("host: "))
        .map(str::to_string)
        .ok_or(NativePluginError::MissingHostTarget)
}

fn validate_host_target(host_target: &str) -> Result<(), NativePluginError> {
    if host_target.contains("windows") || host_target.contains("apple-darwin") || host_target.contains("linux") {
        Ok(())
    } else {
        Err(NativePluginError::UnsupportedHostTarget {
            target: host_target.to_string(),
        })
    }
}

#[cfg(test)]
#[path = "tests/native_plugins/mod.rs"]
mod tests;

#[cfg(test)]
#[path = "tests/native_plugins/toolchain.rs"]
mod toolchain_tests;
