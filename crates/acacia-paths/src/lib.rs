pub mod bundle;
pub mod durable_fs;
mod engine_root;
pub mod install;
pub mod nuget_config;
#[cfg(not(target_arch = "wasm32"))]
pub mod pipeline_cache;
mod private_file;
pub mod project_relative;
pub mod runtime;
mod user_dirs;

pub use engine_root::ManagedToolSource;
#[cfg(not(target_arch = "wasm32"))]
pub use engine_root::engine_output_root;
pub use engine_root::engine_source_root;
pub use private_file::create_private_file;
pub use user_dirs::{data_dir, home_dir};

use std::path::{Path, PathBuf};

#[cfg(unix)]
use std::os::unix::ffi::OsStrExt;
#[cfg(windows)]
use std::os::windows::ffi::OsStrExt;

use uuid::Uuid;

const APPLICATION_DIRECTORY: &str = "acacia";

/// The environment variable that puts all of the user's directories below one.
const HOME_ENV: &str = "ACACIA_HOME";

/// Directory inside a project holding everything a checkout must not carry.
/// Every machine-local store lives under it -- the import store, the build
/// cache, the package checkouts -- so a project needs one ignore rule rather
/// than one per byproduct. The visible root makes generated state easy to inspect.
pub const PROJECT_MACHINE_LOCAL_DIR: &str = "caches";

/// Name of the directory inside a project that holds its build products.
pub const PROJECT_BUILDS_DIR: &str = "builds";

/// A project's build products root: `<project_root>/builds`.
///
/// Each product a build writes, and the editor's script output, lives in its
/// own tree below it. Everything under it is rebuildable and never tracked.
pub fn project_builds_dir(project_root: &Path) -> PathBuf {
    project_root.join(PROJECT_BUILDS_DIR)
}

/// Name of the build cache inside [`PROJECT_MACHINE_LOCAL_DIR`].
pub const PROJECT_CACHE_DIR: &str = "builds";

/// A project's build cache root: `<project_root>/caches/builds`.
///
/// Everything below it is something a build can write again -- the C# `bin`
/// and `obj` redirects, the server build tree, downloaded tooling, script
/// metadata, the package-refresh journal -- so deleting it costs a rebuild and
/// nothing else. Nothing under it is ever tracked.
pub fn project_cache_dir(project_root: &Path) -> PathBuf {
    project_root.join(PROJECT_MACHINE_LOCAL_DIR).join(PROJECT_CACHE_DIR)
}

/// Assembly list written by editor script builds and read by managed importers.
pub fn editor_script_metadata_assembly_list(project_root: &Path) -> PathBuf {
    project_cache_dir(project_root).join("script-metadata/editor-assemblies.txt")
}

/// Assembly list written by the editor's script builds for a project's
/// dedicated server, apart from [`editor_script_metadata_assembly_list`] so
/// that no managed importer loads a server's assemblies.
pub fn editor_server_script_metadata_assembly_list(project_root: &Path) -> PathBuf {
    project_cache_dir(project_root).join("script-metadata/editor-server-assemblies.txt")
}

/// Name of the package checkout root inside [`PROJECT_MACHINE_LOCAL_DIR`].
pub const PROJECT_PACKAGES_DIR: &str = "packages";

/// A project's package checkout root: `<project_root>/caches/packages`.
///
/// Each entry below it is one package extracted read-only at the commit
/// `packages.lock` names, so the whole tree is reproducible from the lockfile
/// and is never tracked. A developer who deletes it pays a re-checkout.
pub fn project_packages_dir(project_root: &Path) -> PathBuf {
    project_root.join(PROJECT_MACHINE_LOCAL_DIR).join(PROJECT_PACKAGES_DIR)
}

/// Name of the generated-binding root inside [`PROJECT_MACHINE_LOCAL_DIR`].
pub const PROJECT_BINDINGS_DIR: &str = "bindings";

/// Subdirectory under an editor or build tree holding harvested script
/// metadata and manifests.
pub const SCRIPTS_NATIVE_SUBDIR: &str = "scripts-native";

/// Relative directory holding the editor's script build outputs and manifests.
pub const EDITOR_SCRIPTS_NATIVE_DIR: &str = "builds/editor/debug/scripts-native";

/// A project's editor script output directory:
/// `<project_root>/builds/editor/debug/scripts-native`.
pub fn editor_scripts_native_dir(project_root: &Path) -> PathBuf {
    project_root.join(EDITOR_SCRIPTS_NATIVE_DIR)
}

/// The script output directory of a project's dedicated server in the editor,
/// beside the client's [`editor_scripts_native_dir`]:
/// `<project_root>/builds/editor/debug/scripts-native-server`.
pub fn editor_server_scripts_native_dir(project_root: &Path) -> PathBuf {
    project_root.join("builds/editor/debug/scripts-native-server")
}

/// A project's generated-binding root: `<project_root>/caches/bindings`.
///
/// Descriptors published here are the input of the managed source generators,
/// fed to the compiler as `AdditionalFiles`. They are deliberately *not* under
/// [`PROJECT_CACHE_DIR`], which a `dotnet clean` wipes -- a build that deletes
/// its own generator input would not recover until the next import -- and
/// deliberately not under the asset root, where the watcher would take them for
/// new assets and import them right back. They are republished from the import
/// store on demand, so the tree is disposable and never tracked.
pub fn project_bindings_dir(project_root: &Path) -> PathBuf {
    project_root.join(PROJECT_MACHINE_LOCAL_DIR).join(PROJECT_BINDINGS_DIR)
}

/// Name of the compiled shader and material cache root inside
/// [`PROJECT_MACHINE_LOCAL_DIR`].
pub const PROJECT_SHADERS_DIR: &str = "shaders";

/// A project's compiled shader and material cache root:
/// `<project_root>/caches/shaders`.
///
/// Per-unit compiled shader backend artifacts and compiled material descriptors
/// persist here across targets and backends. Like [`project_bindings_dir`], it
/// sits beside [`PROJECT_CACHE_DIR`] rather than inside it so `dotnet clean`
/// does not wipe cached shader compilations, and outside the import store whose
/// root layout rejects unknown directories. Everything under it is rebuildable
/// and never tracked.
pub fn project_shaders_dir(project_root: &Path) -> PathBuf {
    project_root.join(PROJECT_MACHINE_LOCAL_DIR).join(PROJECT_SHADERS_DIR)
}

#[derive(Debug, thiserror::Error)]
pub enum AcaciaPathError {
    #[error("the platform {0} directory is unavailable")]
    MissingPlatformDirectory(&'static str),
    #[error("ACACIA_HOME must name an absolute directory: {}", .0.display())]
    InvalidPortableRoot(PathBuf),
    #[error("the engine source is not a Git checkout, and its stamp {} cannot be read: {source}", path.display())]
    UnreadableEngineStamp {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("canonicalize the engine source {}: {source}", path.display())]
    CanonicalizeEngineSource {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcaciaPaths {
    settings_dir: PathBuf,
    state_dir: PathBuf,
    data_dir: PathBuf,
    cache_dir: PathBuf,
    logs_dir: PathBuf,
}

impl AcaciaPaths {
    /// The user's directories: all below `ACACIA_HOME` when it is set, else
    /// the platform's. The caches of an installed engine are in the folder its
    /// installer made for them (`install::Bundle::cache_dir`).
    pub fn discover() -> Result<Self, AcaciaPathError> {
        let root = std::env::var_os(HOME_ENV).map(PathBuf::from);
        Self::discover_with(root.as_deref(), install::InstallLayout::current().as_ref())
    }

    fn discover_with(root: Option<&Path>, layout: Option<&install::InstallLayout>) -> Result<Self, AcaciaPathError> {
        if let Some(root) = root {
            if !root.is_absolute() {
                return Err(AcaciaPathError::InvalidPortableRoot(root.to_owned()));
            }
            return Ok(Self::from_root(root));
        }
        Self::discover_from_dirs(&user_dirs::PlatformDirs::current(), layout)
    }

    pub(crate) fn discover_from_dirs(
        dirs: &user_dirs::PlatformDirs,
        layout: Option<&install::InstallLayout>,
    ) -> Result<Self, AcaciaPathError> {
        let local_data_root = dirs
            .data_local
            .as_deref()
            .or(dirs.config_local.as_deref())
            .or(dirs.state.as_deref())
            .or(dirs.cache.as_deref())
            .ok_or(AcaciaPathError::MissingPlatformDirectory("user data"))?;
        let application_data_root = local_data_root.join(APPLICATION_DIRECTORY);
        let settings_dir = dirs
            .config_local
            .as_deref()
            .map(|root| root.join(APPLICATION_DIRECTORY).join("settings"))
            .unwrap_or_else(|| application_data_root.join("settings"));
        let state_dir = dirs
            .state
            .as_deref()
            .map(|root| root.join(APPLICATION_DIRECTORY))
            .unwrap_or_else(|| application_data_root.join("state"));
        let cache_dir = layout
            .and_then(install::InstallLayout::bundle)
            .and_then(install::Bundle::cache_dir)
            .filter(|dir| dir.is_dir())
            .or_else(|| dirs.cache.as_deref().map(|root| root.join(APPLICATION_DIRECTORY)))
            .unwrap_or_else(|| application_data_root.join("cache"));
        let logs_dir = platform_logs_dir(&state_dir, dirs.home.as_deref());

        Ok(Self {
            settings_dir,
            state_dir,
            data_dir: application_data_root.join("data"),
            cache_dir,
            logs_dir,
        })
    }

    pub fn from_root(root: impl AsRef<Path>) -> Self {
        let root = root.as_ref();
        Self {
            settings_dir: root.join("settings"),
            state_dir: root.join("state"),
            data_dir: root.join("data"),
            cache_dir: root.join("cache"),
            logs_dir: root.join("logs"),
        }
    }

    pub fn settings_dir(&self) -> &Path {
        &self.settings_dir
    }

    pub fn state_dir(&self) -> &Path {
        &self.state_dir
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn cache_dir(&self) -> &Path {
        &self.cache_dir
    }

    pub fn native_build_cache_dir(&self) -> PathBuf {
        self.cache_dir.join("native-builds")
    }

    pub fn logs_dir(&self) -> &Path {
        &self.logs_dir
    }

    pub fn launcher_settings_file(&self) -> PathBuf {
        self.settings_dir.join("launcher.toml")
    }

    pub fn launcher_state_file(&self) -> PathBuf {
        self.state_dir.join("launcher.toml")
    }

    pub fn launcher_cache_dir(&self) -> PathBuf {
        self.cache_dir.join("launcher")
    }

    pub fn launcher_logs_dir(&self) -> PathBuf {
        self.logs_dir.join("launcher")
    }

    pub fn project_state_dir(&self, project_root: &Path) -> PathBuf {
        self.state_dir.join("projects").join(project_path_key(project_root))
    }

    pub fn dock_layout_file(&self, project_root: &Path) -> PathBuf {
        self.project_state_dir(project_root)
            .join("editor")
            .join("dock-layout.toml")
    }

    pub fn scene_view_file(&self, project_root: &Path) -> PathBuf {
        self.project_state_dir(project_root)
            .join("editor")
            .join("scene-view.toml")
    }

    /// Which viewport overlays the user shows or hides in the project at
    /// `project_root`.
    pub fn viewport_overlays_file(&self, project_root: &Path) -> PathBuf {
        self.project_state_dir(project_root)
            .join("editor")
            .join("viewport-overlays.toml")
    }

    /// The current user's settings for the project at `project_root`, kept
    /// outside the project.
    pub fn project_settings_dir(&self, project_root: &Path) -> PathBuf {
        self.settings_dir.join("projects").join(project_path_key(project_root))
    }

    pub fn package_overrides_file(&self, project_root: &Path) -> PathBuf {
        self.project_settings_dir(project_root).join("package-overrides.toml")
    }

    pub fn package_git_cache_dir(&self) -> PathBuf {
        self.cache_dir.join("packages").join("git")
    }

    pub fn package_registry_cache_dir(&self) -> PathBuf {
        self.cache_dir.join("packages").join("registry")
    }

    pub fn templates_dir(&self) -> PathBuf {
        self.data_dir.join("templates")
    }
}

pub fn project_path_key(project_root: &Path) -> String {
    let normalized = project_root
        .canonicalize()
        .unwrap_or_else(|_| project_root.to_path_buf());
    let identity = project_identity_bytes(&normalized);
    Uuid::new_v5(&Uuid::NAMESPACE_URL, &identity).simple().to_string()
}

fn project_identity_bytes(path: &Path) -> Vec<u8> {
    let mut identity = b"acacia://project-path/".to_vec();
    extend_with_path_bytes(&mut identity, path);
    identity
}

/// Appends the bytes that name `path`: UTF-16 LE on Windows, the raw bytes
/// elsewhere, so distinct paths never share a key.
fn extend_with_path_bytes(bytes: &mut Vec<u8>, path: &Path) {
    #[cfg(unix)]
    bytes.extend_from_slice(path.as_os_str().as_bytes());
    #[cfg(windows)]
    for unit in path.as_os_str().encode_wide() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    #[cfg(not(any(unix, windows)))]
    bytes.extend_from_slice(path.as_os_str().to_string_lossy().as_bytes());
}

#[cfg(any(test, target_os = "macos"))]
pub(crate) fn macos_logs_dir(state_dir: &Path, home: Option<&Path>) -> PathBuf {
    home.map(|dir| dir.join("Library").join("Logs").join(APPLICATION_DIRECTORY))
        .unwrap_or_else(|| state_dir.join("logs"))
}

#[cfg(target_os = "macos")]
fn platform_logs_dir(state_dir: &Path, home: Option<&Path>) -> PathBuf {
    macos_logs_dir(state_dir, home)
}

#[cfg(not(target_os = "macos"))]
fn platform_logs_dir(state_dir: &Path, _home: Option<&Path>) -> PathBuf {
    state_dir.join("logs")
}

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;

/// Error returned when locating the workspace root from the current directory.
#[derive(Debug, thiserror::Error)]
pub enum WorkspaceRootError {
    #[error("failed to determine current directory: {0}")]
    CurrentDir(#[source] std::io::Error),
    #[error("read {}: {source}", path.display())]
    ReadManifest {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("could not find workspace Cargo.toml")]
    NotFound,
}

/// Return the workspace root: the nearest ancestor of the current directory
/// whose `Cargo.toml` declares `[workspace]`.
pub fn find_workspace_root() -> Result<PathBuf, WorkspaceRootError> {
    let mut dir = std::env::current_dir().map_err(WorkspaceRootError::CurrentDir)?;
    loop {
        let manifest = dir.join("Cargo.toml");
        if manifest.exists() {
            let text = std::fs::read_to_string(&manifest).map_err(|source| WorkspaceRootError::ReadManifest {
                path: manifest.clone(),
                source,
            })?;
            if text.contains("[workspace]") {
                return Ok(dir);
            }
        }
        if !dir.pop() {
            return Err(WorkspaceRootError::NotFound);
        }
    }
}
