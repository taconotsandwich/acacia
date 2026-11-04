use std::{
    ffi::OsString,
    fs::{File, OpenOptions},
    path::{Path, PathBuf},
    process::Command,
};

use acacia_asset::{Sha256Digest, hash_file};

use crate::manifest::ProjectManifest;

mod cargo_graph;
pub mod editor_image;
mod engine_source;
mod image_manifest;
pub mod play_image;
mod runtime_build;
mod shared_build;

pub use engine_source::EngineSource;
pub use runtime_build::build_runtime_plugins;

#[derive(Clone, Debug)]
pub struct ResolvedNativePlugin {
    pub key: String,
    pub package_name: String,
    pub library_name: String,
    pub crate_dir: PathBuf,
    pub workspace_root: PathBuf,
    pub cargo_manifest: toml::Value,
    /// Whether `acacia-script-rs` is in this crate's resolved graph. That makes
    /// Play link the crate statically, and says nothing else: the crate may
    /// declare no scripts, and it may also export C functions.
    pub links_script_api: bool,
    pub features: crate::native_plugin_features::NativePluginFeatures,
}

impl ResolvedNativePlugin {
    pub fn configure_build(&self, command: &mut Command, server: bool) {
        configure_native_plugin_build(command, &self.cargo_manifest, &self.features, server);
    }

    pub fn declares_test_feature(&self) -> bool {
        self.cargo_manifest
            .get("features")
            .and_then(toml::Value::as_table)
            .is_some_and(|features| features.contains_key("acacia-tests"))
    }

    /// Explicit test builds also link crates whose script API is optional.
    /// This does not change the resolved ordinary gameplay graph.
    pub fn needs_script_host(&self, project_tests: bool) -> bool {
        self.links_script_api || (project_tests && self.declares_test_feature())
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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HostPluginRole {
    Client,
    Server,
}

pub fn configure_native_plugin_build(
    command: &mut Command,
    cargo_manifest: &toml::Value,
    features: &crate::native_plugin_features::NativePluginFeatures,
    server: bool,
) {
    command.env_remove("ACACIA_SERVER");
    if server {
        command.env("ACACIA_SERVER", "1");
    }

    let server_feature = server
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
    Toolchain(String),
    #[error("native plugin '{plugin}': failed to resolve script dependencies: {message}")]
    ScriptDependencies { plugin: String, message: String },
    #[error(
        "native plugin key '{key}' is invalid; keys must start with an ASCII letter or digit and contain only ASCII letters, digits, '.', '-', or '_'"
    )]
    InvalidKey { key: String },

    #[error(
        "native plugin key '{key}' is reserved for an engine managed import; choose a different project key"
    )]
    ReservedImportName { key: String },

    #[error("failed to resolve project directory {path}: {source}")]
    ResolveProjectDirectory {
        path: PathBuf,
        source: std::io::Error,
    },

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

    #[error("native plugin '{plugin}': failed to run cargo: {source}")]
    CargoUnavailable {
        plugin: String,
        source: std::io::Error,
    },

    #[error("native plugin '{plugin}' failed to build for the host:\n{message}")]
    BuildFailed { plugin: String, message: String },

    #[error("native plugin '{plugin}': build cancelled")]
    BuildCancelled { plugin: String },

    #[error("native plugin '{plugin}': expected host dynamic library at {path} after cargo build")]
    MissingArtifact { plugin: String, path: PathBuf },

    #[error(
        "native plugin '{plugin}' is marked as an importer but {path} [lib].crate-type does not include 'cdylib'"
    )]
    MissingImporterCdylib { plugin: String, path: PathBuf },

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

    #[error(
        "native plugin '{plugin}': content-addressed host artifact {path} has digest {actual}, expected {expected}"
    )]
    SnapshotDigestMismatch {
        plugin: String,
        path: PathBuf,
        expected: Sha256Digest,
        actual: Sha256Digest,
    },
}

pub fn resolve_native_plugins(
    project_dir: &Path,
    manifest: &ProjectManifest,
    deadline: Option<std::time::Instant>,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<Vec<ResolvedNativePlugin>, NativePluginError> {
    acacia_process_supervisor::check_cancellation(
        "resolve native scripts",
        deadline,
        should_cancel,
    )?;
    if manifest.native_plugins.is_empty() {
        return Ok(Vec::new());
    }
    resolve_native_plugins_for_target(
        project_dir,
        manifest,
        &rustc_host_target(deadline, should_cancel)?,
        false,
        deadline,
        should_cancel,
    )
}

pub fn resolve_native_plugins_for_target(
    project_dir: &Path,
    manifest: &ProjectManifest,
    target: &str,
    server: bool,
    deadline: Option<std::time::Instant>,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<Vec<ResolvedNativePlugin>, NativePluginError> {
    acacia_process_supervisor::check_cancellation(
        "resolve native script graph",
        deadline,
        should_cancel,
    )?;
    let project_dir = resolve_project_dir(project_dir)?;
    let mut plugins = resolve_native_plugins_at(&project_dir, manifest, true)?;
    for plugin in &mut plugins {
        let (scripts, workspace_root) = cargo_graph::resolve(
            &project_dir,
            plugin,
            target,
            server,
            deadline,
            should_cancel,
        )?;
        plugin.links_script_api = scripts;
        plugin.workspace_root = workspace_root.into_std_path_buf();
    }
    Ok(plugins)
}

fn resolve_native_plugins_at(
    project_dir: &Path,
    manifest: &ProjectManifest,
    include_runtime_only: bool,
) -> Result<Vec<ResolvedNativePlugin>, NativePluginError> {
    let mut entries = manifest
        .native_plugins
        .iter()
        .filter(|(_, dependency)| include_runtime_only || dependency.importers)
        .collect::<Vec<_>>();
    entries.sort_by_key(|&(name, _)| name);

    entries
        .into_iter()
        .map(|(key, dependency)| {
            validate_plugin_key(key)?;
            let crate_dir_path = project_dir.join(&dependency.path);
            let crate_dir = std::fs::canonicalize(&crate_dir_path).map_err(|source| {
                NativePluginError::ResolvePluginDirectory {
                    plugin: key.clone(),
                    path: crate_dir_path,
                    source,
                }
            })?;
            let manifest_path = crate_dir.join("Cargo.toml");
            let manifest_text = std::fs::read_to_string(&manifest_path).map_err(|source| {
                NativePluginError::ReadManifest {
                    plugin: key.clone(),
                    path: manifest_path.clone(),
                    source,
                }
            })?;
            let cargo_manifest =
                toml::from_str::<toml::Value>(&manifest_text).map_err(|source| {
                    NativePluginError::ParseManifest {
                        plugin: key.clone(),
                        path: manifest_path.clone(),
                        source: Box::new(source),
                    }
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
            let library_name = cargo_manifest
                .get("lib")
                .and_then(|library| library.get("name"))
                .and_then(toml::Value::as_str)
                .map(str::to_owned)
                .unwrap_or_else(|| package_name.replace('-', "_"));
            Ok(ResolvedNativePlugin {
                key: key.clone(),
                package_name,
                library_name,
                workspace_root: crate_dir.clone(),
                crate_dir,
                cargo_manifest,
                links_script_api: false,
                features: dependency.cargo.clone(),
            })
        })
        .collect()
}

pub fn prepare_host_importer_artifacts(
    project_dir: &Path,
    manifest: &ProjectManifest,
    role: HostPluginRole,
    deadline: Option<std::time::Instant>,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<Vec<HostPluginArtifact>, NativePluginError> {
    acacia_process_supervisor::check_cancellation(
        "prepare native importers",
        deadline,
        should_cancel,
    )?;
    let project_dir = resolve_project_dir(project_dir)?;
    let importer_plugins = resolve_native_plugins_at(&project_dir, manifest, false)?;
    if importer_plugins.is_empty() {
        return Ok(Vec::new());
    }

    let host_target = rustc_host_target(deadline, should_cancel)?;
    validate_host_target(&host_target)?;
    let mut artifacts = Vec::with_capacity(importer_plugins.len());
    for plugin in importer_plugins {
        acacia_process_supervisor::check_cancellation(
            "prepare native importer",
            deadline,
            should_cancel,
        )?;
        if !plugin.declares_cdylib() {
            return Err(NativePluginError::MissingImporterCdylib {
                plugin: plugin.key,
                path: plugin.crate_dir.join("Cargo.toml"),
            });
        }
        let plugin_cache_dir = acacia_paths::project_cache_dir(&project_dir)
            .join("native-importers")
            .join(&plugin.key);
        std::fs::create_dir_all(&plugin_cache_dir).map_err(|source| {
            NativePluginError::PrepareBuildDirectory {
                plugin: plugin.key.clone(),
                path: plugin_cache_dir.clone(),
                source,
            }
        })?;
        let build_lock_path = plugin_cache_dir.join("build.lock");
        let _build_lock = acacia_process_supervisor::lock_file(
            open_build_lock(&plugin.key, &build_lock_path)?,
            "lock native importer build",
            deadline,
            should_cancel,
        )?;

        let target_dir = plugin_cache_dir.join("target");
        let mut command = importer_command(&project_dir, &plugin, &host_target, &target_dir, role)?;
        let output = acacia_process_supervisor::run_captured(
            &mut command,
            "build native importer",
            deadline,
            should_cancel,
        )?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let stdout = String::from_utf8_lossy(&output.stdout);
            let message = if stderr.trim().is_empty() {
                stdout.trim().to_string()
            } else {
                stderr.trim().to_string()
            };
            return Err(NativePluginError::BuildFailed {
                plugin: plugin.key,
                message,
            });
        }

        let artifact_path = target_dir
            .join(&host_target)
            .join("debug")
            .join(acacia_dylib::dylib_filename(&plugin.library_name));
        if !artifact_path.is_file() {
            return Err(NativePluginError::MissingArtifact {
                plugin: plugin.key,
                path: artifact_path,
            });
        }
        acacia_process_supervisor::check_cancellation(
            "publish native importer",
            deadline,
            should_cancel,
        )?;
        let (snapshot_path, library_sha256) = snapshot_host_artifact(
            &plugin.key,
            &artifact_path,
            &plugin_cache_dir.join("artifacts"),
        )?;
        artifacts.push(HostPluginArtifact {
            key: plugin.key,
            package_name: plugin.package_name,
            path: snapshot_path,
            library_sha256,
        });
    }
    Ok(artifacts)
}

fn resolve_project_dir(project_dir: &Path) -> Result<PathBuf, NativePluginError> {
    std::fs::canonicalize(project_dir).map_err(|source| {
        NativePluginError::ResolveProjectDirectory {
            path: project_dir.to_path_buf(),
            source,
        }
    })
}

fn snapshot_host_artifact(
    plugin: &str,
    artifact_path: &Path,
    snapshot_root: &Path,
) -> Result<(PathBuf, Sha256Digest), NativePluginError> {
    acacia_dylib::importer_dependencies::validate_importer_dependencies(artifact_path).map_err(
        |source| NativePluginError::UnsupportedImporterDependencies {
            plugin: plugin.into(),
            source,
        },
    )?;
    let digest = host_artifact_digest(plugin, artifact_path)?;
    let snapshot_dir = snapshot_root.join(digest.as_str());
    std::fs::create_dir_all(&snapshot_dir).map_err(|source| {
        NativePluginError::SnapshotArtifact {
            plugin: plugin.to_owned(),
            path: snapshot_dir.clone(),
            source,
        }
    })?;
    let filename = artifact_path
        .file_name()
        .expect("a Cargo dynamic library path always has a file name");
    let snapshot_path = snapshot_dir.join(filename);
    if snapshot_path.exists() {
        let existing_digest = host_artifact_digest(plugin, &snapshot_path)?;
        if existing_digest == digest {
            return Ok((snapshot_path, digest));
        }
        return Err(NativePluginError::SnapshotDigestMismatch {
            plugin: plugin.to_owned(),
            path: snapshot_path,
            expected: digest,
            actual: existing_digest,
        });
    }

    let temporary_path = snapshot_dir.join(format!(".{}.tmp", filename.to_string_lossy()));
    std::fs::copy(artifact_path, &temporary_path).map_err(|source| {
        NativePluginError::SnapshotArtifact {
            plugin: plugin.to_owned(),
            path: temporary_path.clone(),
            source,
        }
    })?;
    std::fs::rename(&temporary_path, &snapshot_path).map_err(|source| {
        NativePluginError::SnapshotArtifact {
            plugin: plugin.to_owned(),
            path: snapshot_path.clone(),
            source,
        }
    })?;
    let snapshot_digest = host_artifact_digest(plugin, &snapshot_path)?;
    if snapshot_digest != digest {
        return Err(NativePluginError::SnapshotDigestMismatch {
            plugin: plugin.to_owned(),
            path: snapshot_path,
            expected: digest,
            actual: snapshot_digest,
        });
    }
    Ok((snapshot_path, digest))
}

fn host_artifact_digest(plugin: &str, path: &Path) -> Result<Sha256Digest, NativePluginError> {
    hash_file(path).map_err(|source| NativePluginError::SnapshotArtifact {
        plugin: plugin.to_owned(),
        path: path.to_path_buf(),
        source,
    })
}

fn validate_plugin_key(key: &str) -> Result<(), NativePluginError> {
    if acacia_dylib::is_engine_import_name(key) {
        return Err(NativePluginError::ReservedImportName {
            key: key.to_string(),
        });
    }
    let mut chars = key.chars();
    let valid_start = chars
        .next()
        .is_some_and(|value| value.is_ascii_alphanumeric());
    let valid_rest =
        chars.all(|value| value.is_ascii_alphanumeric() || matches!(value, '.' | '-' | '_'));
    if valid_start && valid_rest {
        Ok(())
    } else {
        Err(NativePluginError::InvalidKey {
            key: key.to_string(),
        })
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
    if host_target.contains("windows")
        || host_target.contains("apple-darwin")
        || host_target.contains("linux")
    {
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

fn importer_command(
    project_dir: &Path,
    plugin: &ResolvedNativePlugin,
    host_target: &str,
    target_dir: &Path,
    role: HostPluginRole,
) -> Result<Command, NativePluginError> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
    let mut command = Command::new(cargo);
    command
        .arg("build")
        .arg("--manifest-path")
        .arg(plugin.crate_dir.join("Cargo.toml"))
        .arg("--target")
        .arg(host_target)
        .arg("--target-dir")
        .arg(target_dir)
        .current_dir(&plugin.crate_dir);
    plugin.configure_build(&mut command, role == HostPluginRole::Server);
    acacia_engine_identity::toolchain::configure(&mut command, &project_dir.join("engine"))
        .map_err(NativePluginError::Toolchain)?;
    Ok(command)
}

#[cfg(test)]
#[path = "tests/native_plugins/toolchain.rs"]
mod toolchain_tests;
