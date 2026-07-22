use std::{
    ffi::OsString,
    fs::{File, OpenOptions},
    io::Read,
    path::{Path, PathBuf},
    process::Command,
};

use sha2::{Digest, Sha256};

use crate::manifest::ProjectManifest;

#[derive(Clone, Debug)]
pub struct ResolvedNativePlugin {
    pub key: String,
    pub package_name: String,
    pub library_name: String,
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
    pub library_name: String,
    pub path: PathBuf,
}

#[derive(Debug, thiserror::Error)]
pub enum NativePluginError {
    #[error(
        "native plugin key '{key}' is invalid; keys must start with an ASCII letter or digit and contain only ASCII letters, digits, '.', '-', or '_'"
    )]
    InvalidKey { key: String },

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

    #[error("native plugin '{plugin}': failed to snapshot host artifact {path}: {source}")]
    SnapshotArtifact {
        plugin: String,
        path: PathBuf,
        source: std::io::Error,
    },

    #[error(
        "native plugin '{plugin}': content-addressed host artifact {path} does not match digest {digest}"
    )]
    SnapshotDigestMismatch {
        plugin: String,
        path: PathBuf,
        digest: String,
    },
}

pub fn resolve_native_plugins(
    project_dir: &Path,
    manifest: &ProjectManifest,
) -> Result<Vec<ResolvedNativePlugin>, NativePluginError> {
    let project_dir = resolve_project_dir(project_dir)?;
    resolve_native_plugins_at(&project_dir, manifest, true)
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
    entries.sort_by(|(left, _), (right, _)| left.cmp(right));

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
    let project_dir = resolve_project_dir(project_dir)?;
    let importer_plugins = resolve_native_plugins_at(&project_dir, manifest, false)?;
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
            .join(acacia_dylib::dylib_filename(&plugin.library_name));
        if !artifact_path.is_file() {
            return Err(NativePluginError::MissingArtifact {
                plugin: plugin.key,
                path: artifact_path,
            });
        }
        let snapshot_path = snapshot_host_artifact(
            &plugin.key,
            &artifact_path,
            &plugin_cache_dir.join("artifacts"),
        )?;
        artifacts.push(HostPluginArtifact {
            key: plugin.key,
            library_name: plugin.library_name,
            path: snapshot_path,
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
) -> Result<PathBuf, NativePluginError> {
    let digest = host_artifact_digest(plugin, artifact_path)?;
    let snapshot_dir = snapshot_root.join(&digest);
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
            return Ok(snapshot_path);
        }
        return Err(NativePluginError::SnapshotDigestMismatch {
            plugin: plugin.to_owned(),
            path: snapshot_path,
            digest,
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
    Ok(snapshot_path)
}

fn host_artifact_digest(plugin: &str, path: &Path) -> Result<String, NativePluginError> {
    let mut file = File::open(path).map_err(|source| NativePluginError::SnapshotArtifact {
        plugin: plugin.to_owned(),
        path: path.to_path_buf(),
        source,
    })?;
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read =
            file.read(&mut buffer)
                .map_err(|source| NativePluginError::SnapshotArtifact {
                    plugin: plugin.to_owned(),
                    path: path.to_path_buf(),
                    source,
                })?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    let bytes = hasher.finalize();
    let mut digest = String::with_capacity(bytes.len() * 2);
    const HEX: &[u8; 16] = b"0123456789abcdef";
    for byte in bytes {
        digest.push(char::from(HEX[usize::from(byte >> 4)]));
        digest.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    Ok(digest)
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
        write_importer_plugin_with_options(project_dir, key, package_name, None, false);
    }

    fn write_importer_plugin_with_options(
        project_dir: &Path,
        key: &str,
        package_name: &str,
        library_name: Option<&str>,
        server_variant: bool,
    ) {
        let crate_dir = project_dir.join("plugins").join(key);
        std::fs::create_dir_all(crate_dir.join("src")).unwrap();
        let library_name = library_name
            .map(|name| format!("name = \"{name}\"\n"))
            .unwrap_or_default();
        let features = if server_variant {
            "\n[features]\nserver = []\n"
        } else {
            ""
        };
        std::fs::write(
            crate_dir.join("Cargo.toml"),
            format!(
                "[package]\nname = \"{package_name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[lib]\n{library_name}crate-type = [\"cdylib\"]\n{features}\n[workspace]\n"
            ),
        )
        .unwrap();
        let source = if server_variant {
            "#[cfg(feature = \"server\")]\n#[no_mangle]\npub extern \"C\" fn importer_probe() -> u32 { 11 }\n\n#[cfg(not(feature = \"server\"))]\n#[no_mangle]\npub extern \"C\" fn importer_probe() -> u32 { 7 }\n"
        } else {
            "#[no_mangle]\npub extern \"C\" fn importer_probe() -> u32 { 7 }\n"
        };
        std::fs::write(crate_dir.join("src/lib.rs"), source).unwrap();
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
        assert_eq!(resolved[0].library_name, "alpha_plugin");
        assert!(resolved[0].crate_dir.is_absolute());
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
        assert_eq!(artifacts[0].library_name, "sample_importer");
        assert!(artifacts[0].path.is_file());
        assert!(artifacts[0].path.is_absolute());
    }

    #[test]
    fn host_importer_build_ignores_runtime_only_plugin_crates() {
        let project = tempfile::tempdir().unwrap();
        let manifest =
            importer_manifest("runtime = { path = \"plugins/not-present\", importers = false }");

        let artifacts =
            prepare_host_importer_artifacts(project.path(), &manifest, HostPluginRole::Client)
                .unwrap();

        assert!(artifacts.is_empty());
    }

    #[test]
    fn relative_project_path_and_explicit_library_name_resolve_the_host_artifact() {
        let current_dir = std::fs::canonicalize(std::env::current_dir().unwrap()).unwrap();
        let project = tempfile::Builder::new()
            .prefix("acacia-relative-native-plugin-")
            .tempdir_in(&current_dir)
            .unwrap();
        write_importer_plugin_with_options(
            project.path(),
            "sample",
            "sample-package",
            Some("custom_importer"),
            false,
        );
        let manifest =
            importer_manifest("sample = { path = \"plugins/sample\", importers = true }");
        let relative_project = project.path().strip_prefix(&current_dir).unwrap();

        let resolved = resolve_native_plugins(relative_project, &manifest).unwrap();
        assert_eq!(resolved[0].package_name, "sample-package");
        assert_eq!(resolved[0].library_name, "custom_importer");
        assert!(resolved[0].crate_dir.is_absolute());

        let artifacts =
            prepare_host_importer_artifacts(relative_project, &manifest, HostPluginRole::Client)
                .unwrap();
        assert_eq!(artifacts[0].library_name, "custom_importer");
        let expected_filename = acacia_dylib::dylib_filename("custom_importer");
        assert_eq!(
            artifacts[0].path.file_name().unwrap(),
            std::ffi::OsStr::new(&expected_filename)
        );
        assert!(artifacts[0].path.is_absolute());
        assert!(artifacts[0].path.is_file());
    }

    #[test]
    fn client_and_server_builds_keep_distinct_immutable_snapshots() {
        let project = tempfile::tempdir().unwrap();
        write_importer_plugin_with_options(project.path(), "sample", "sample-importer", None, true);
        let manifest =
            importer_manifest("sample = { path = \"plugins/sample\", importers = true }");

        let client =
            prepare_host_importer_artifacts(project.path(), &manifest, HostPluginRole::Client)
                .unwrap()
                .remove(0);
        let client_bytes = std::fs::read(&client.path).unwrap();
        let server =
            prepare_host_importer_artifacts(project.path(), &manifest, HostPluginRole::Server)
                .unwrap()
                .remove(0);

        assert_ne!(client.path, server.path);
        assert_eq!(std::fs::read(&client.path).unwrap(), client_bytes);
        assert_ne!(std::fs::read(&server.path).unwrap(), client_bytes);
        assert!(client.path.is_file());
        assert!(server.path.is_file());
    }
}
