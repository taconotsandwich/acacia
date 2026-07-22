use std::{
    ffi::OsString,
    fs::{File, OpenOptions},
    path::{Path, PathBuf},
    process::Command,
};

use crate::manifest::ProjectManifest;

#[derive(Clone, Debug)]
pub struct ResolvedNativePlugin {
    pub key: String,
    pub package_name: String,
    pub crate_dir: PathBuf,
    pub cargo_manifest: toml::Value,
    pub importers: bool,
}

impl ResolvedNativePlugin {
    pub fn declares_server_feature(&self) -> bool {
        self.cargo_manifest
            .get("features")
            .and_then(toml::Value::as_table)
            .is_some_and(|features| features.contains_key("server"))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HostPluginRole {
    Client,
    Server,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HostPluginArtifact {
    pub key: String,
    pub package_name: String,
    pub path: PathBuf,
}

#[derive(Debug, thiserror::Error)]
pub enum NativePluginError {
    #[error(
        "native plugin key '{key}' is invalid; keys must start with an ASCII letter or digit and contain only ASCII letters, digits, '.', '-', or '_'"
    )]
    InvalidKey { key: String },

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

    #[error("failed to run rustc to determine the host target: {source}")]
    RustcUnavailable { source: std::io::Error },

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

    #[error("native plugin '{plugin}': expected host dynamic library at {path} after cargo build")]
    MissingArtifact { plugin: String, path: PathBuf },
}

pub fn resolve_native_plugins(
    project_dir: &Path,
    manifest: &ProjectManifest,
) -> Result<Vec<ResolvedNativePlugin>, NativePluginError> {
    let mut entries = manifest.native_plugins.iter().collect::<Vec<_>>();
    entries.sort_by(|(left, _), (right, _)| left.cmp(right));

    entries
        .into_iter()
        .map(|(key, dependency)| {
            validate_plugin_key(key)?;
            let crate_dir = project_dir.join(&dependency.path);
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
            Ok(ResolvedNativePlugin {
                key: key.clone(),
                package_name,
                crate_dir,
                cargo_manifest,
                importers: dependency.importers,
            })
        })
        .collect()
}

pub fn prepare_host_importer_artifacts(
    project_dir: &Path,
    manifest: &ProjectManifest,
    role: HostPluginRole,
) -> Result<Vec<HostPluginArtifact>, NativePluginError> {
    let plugins = resolve_native_plugins(project_dir, manifest)?;
    let importer_plugins = plugins
        .into_iter()
        .filter(|plugin| plugin.importers)
        .collect::<Vec<_>>();
    if importer_plugins.is_empty() {
        return Ok(Vec::new());
    }

    let host_target = rustc_host_target()?;
    validate_host_target(&host_target)?;
    let mut artifacts = Vec::with_capacity(importer_plugins.len());
    for plugin in importer_plugins {
        let plugin_cache_dir = project_dir
            .join(".acacia-cache")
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
        let build_lock = open_build_lock(&plugin.key, &build_lock_path)?;
        build_lock
            .lock()
            .map_err(|source| NativePluginError::LockBuild {
                plugin: plugin.key.clone(),
                path: build_lock_path,
                source,
            })?;

        let target_dir = plugin_cache_dir.join("target");
        let cargo = std::env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
        let mut command = Command::new(cargo);
        command
            .arg("build")
            .arg("--manifest-path")
            .arg(plugin.crate_dir.join("Cargo.toml"))
            .arg("--target")
            .arg(&host_target)
            .arg("--target-dir")
            .arg(&target_dir)
            .current_dir(&plugin.crate_dir);
        if role == HostPluginRole::Server {
            command.env("ACACIA_SERVER", "1");
            if plugin.declares_server_feature() {
                command
                    .arg("--no-default-features")
                    .arg("--features")
                    .arg("server");
            }
        }
        let output = command
            .output()
            .map_err(|source| NativePluginError::CargoUnavailable {
                plugin: plugin.key.clone(),
                source,
            })?;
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
            .join(acacia_dylib::dylib_filename(&plugin.package_name));
        if !artifact_path.is_file() {
            return Err(NativePluginError::MissingArtifact {
                plugin: plugin.key,
                path: artifact_path,
            });
        }
        artifacts.push(HostPluginArtifact {
            key: plugin.key,
            package_name: plugin.package_name,
            path: artifact_path,
        });
    }
    Ok(artifacts)
}

fn validate_plugin_key(key: &str) -> Result<(), NativePluginError> {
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

fn rustc_host_target() -> Result<String, NativePluginError> {
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| OsString::from("rustc"));
    let output = Command::new(rustc)
        .arg("-vV")
        .output()
        .map_err(|source| NativePluginError::RustcUnavailable { source })?;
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
mod tests {
    use super::*;

    fn write_importer_plugin(project_dir: &Path, key: &str, package_name: &str) {
        let crate_dir = project_dir.join("plugins").join(key);
        std::fs::create_dir_all(crate_dir.join("src")).unwrap();
        std::fs::write(
            crate_dir.join("Cargo.toml"),
            format!(
                "[package]\nname = \"{package_name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[lib]\ncrate-type = [\"cdylib\"]\n"
            ),
        )
        .unwrap();
        std::fs::write(
            crate_dir.join("src/lib.rs"),
            "#[no_mangle]\npub extern \"C\" fn importer_probe() -> u32 { 7 }\n",
        )
        .unwrap();
    }

    fn importer_manifest(entries: &str) -> ProjectManifest {
        ProjectManifest::from_toml(&format!(
            "[project]\nname = \"native-importer-test\"\n\n[engine]\nversion = \"0.1.0\"\n\n[engine.packages]\nenabled = []\n\n[native_plugins]\n{entries}\n"
        ))
        .unwrap()
    }

    #[test]
    fn resolves_plugins_in_manifest_key_order() {
        let project = tempfile::tempdir().unwrap();
        write_importer_plugin(project.path(), "zeta", "zeta-plugin");
        write_importer_plugin(project.path(), "alpha", "alpha-plugin");
        let manifest = importer_manifest(
            "zeta = { path = \"plugins/zeta\", importers = true }\nalpha = { path = \"plugins/alpha\", importers = true }",
        );

        let resolved = resolve_native_plugins(project.path(), &manifest).unwrap();

        assert_eq!(resolved[0].key, "alpha");
        assert_eq!(resolved[0].package_name, "alpha-plugin");
        assert!(resolved[0].importers);
        assert_eq!(resolved[1].key, "zeta");
    }

    #[test]
    fn builds_declared_importer_for_the_rust_host() {
        let project = tempfile::tempdir().unwrap();
        write_importer_plugin(project.path(), "sample", "sample-importer");
        let manifest =
            importer_manifest("sample = { path = \"plugins/sample\", importers = true }");

        let artifacts =
            prepare_host_importer_artifacts(project.path(), &manifest, HostPluginRole::Client)
                .unwrap();

        assert_eq!(artifacts.len(), 1);
        assert_eq!(artifacts[0].key, "sample");
        assert_eq!(artifacts[0].package_name, "sample-importer");
        assert!(artifacts[0].path.is_file());
    }
}
