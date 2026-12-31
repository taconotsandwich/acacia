use std::ffi::OsString;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};
use std::sync::atomic::{AtomicU64, Ordering};

use acacia_paths::{AcaciaPathError, AcaciaPaths, install::InstallLayout};

use crate::acacia_sdk::AuthoredNugetConfig;

#[path = "dotnet_sdk/control.rs"]
mod control;
pub use control::DotnetSdkControl;

#[path = "dotnet_sdk/install.rs"]
mod install;
#[path = "dotnet_sdk/manifest.rs"]
mod manifest;
pub use manifest::SDK_MANIFEST_SCHEMA;
#[path = "dotnet_sdk/workload.rs"]
mod workload;

#[cfg(test)]
#[path = "tests/dotnet_sdk/mod.rs"]
mod tests;

const TOOLCHAIN_CACHE_COMPONENTS: [&str; 2] = ["toolchains", "dotnet"];
static NEXT_ATOMIC_FILE: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, thiserror::Error)]
pub enum DotnetSdkError {
    #[error(transparent)]
    Process(#[from] acacia_process_supervisor::ProcessRunError),
    #[error(transparent)]
    Paths(#[from] AcaciaPathError),
    #[error("{0}")]
    OutputLock(#[from] crate::DotnetOutputError),
    #[error("unsupported .NET SDK host {os}/{arch}")]
    UnsupportedHost { os: String, arch: String },
    #[error("invalid embedded .NET SDK manifest: manifest is not UTF-8: {0}")]
    ManifestUtf8(#[source] std::str::Utf8Error),
    #[error("invalid embedded .NET SDK manifest: TOML parse failed: {0}")]
    ManifestToml(#[source] toml::de::Error),
    #[error("invalid embedded .NET SDK manifest: global.json parse failed: {0}")]
    GlobalJson(#[source] serde_json::Error),
    #[error("invalid embedded .NET SDK manifest: {0}")]
    Manifest(String),
    #[error(".NET SDK download from {url} failed: {source}")]
    Network {
        url: String,
        #[source]
        source: ureq::Error,
    },
    #[error(".NET SDK download from {url} failed: unexpected content encoding {encoding}")]
    UnexpectedContentEncoding { url: String, encoding: String },
    #[error(".NET SDK download from {url} returned HTTP {status}")]
    HttpStatus { url: String, status: u16 },
    #[error(".NET SDK download exceeded the {limit_bytes}-byte limit")]
    DownloadTooLarge { limit_bytes: u64 },
    #[error(".NET SDK archive SHA-512 mismatch: expected {expected}, found {actual}")]
    ChecksumMismatch { expected: String, actual: String },
    #[error("invalid .NET SDK archive: {0}")]
    Archive(#[source] acacia_download::ArchiveError),
    #[error("invalid provisioned .NET SDK: {0}")]
    InvalidInstall(String),
    #[error("installing the pinned wasm-tools workload failed with {status}: {detail}")]
    WorkloadNonZeroExit { status: ExitStatus, detail: String },
    #[error("{operation} at {path}: {source}")]
    IO {
        operation: &'static str,
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

impl DotnetSdkError {
    pub(crate) fn io(operation: &'static str, path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Self::IO {
            operation,
            path: path.into(),
            source,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DotnetSdk {
    root: PathBuf,
    executable: PathBuf,
    version: String,
    host: String,
    /// The writable directory of this SDK's pin, which `root` may lie outside.
    cache_dir: PathBuf,
    cli_home: PathBuf,
    nuget_packages: Option<PathBuf>,
}

impl DotnetSdk {
    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn executable(&self) -> &Path {
        &self.executable
    }

    pub fn version(&self) -> &str {
        &self.version
    }

    pub fn host(&self) -> &str {
        &self.host
    }

    pub fn cli_home(&self) -> &Path {
        &self.cli_home
    }

    pub fn hostfxr_path(&self) -> Result<PathBuf, DotnetSdkError> {
        install::hostfxr_path(&self.root, &self.host)
    }

    pub fn write_hostfxr_marker(&self, runtime_config: &Path) -> Result<PathBuf, DotnetSdkError> {
        if !runtime_config.is_file() {
            return Err(DotnetSdkError::InvalidInstall(format!(
                "runtime config does not exist: {}",
                runtime_config.display()
            )));
        }
        let directory = runtime_config.parent().ok_or_else(|| {
            DotnetSdkError::InvalidInstall(format!("runtime config has no parent: {}", runtime_config.display()))
        })?;
        let marker_path = directory.join(acacia_scripting_core::DOTNET_HOSTFXR_MARKER_FILE);
        let hostfxr = self.hostfxr_path()?;
        let mut marker_bytes = hostfxr
            .to_str()
            .ok_or_else(|| {
                DotnetSdkError::InvalidInstall(format!("private hostfxr path is not UTF-8: {}", hostfxr.display()))
            })?
            .as_bytes()
            .to_vec();
        marker_bytes.push(b'\n');
        if marker_path.is_file() && std::fs::read(&marker_path).ok().as_deref() == Some(marker_bytes.as_slice()) {
            return Ok(marker_path);
        }
        write_file_atomically(&marker_path, &marker_bytes, ".acacia-hostfxr-marker")?;
        Ok(marker_path)
    }

    pub fn command_in(&self, working_directory: &Path) -> Command {
        let mut command = Command::new(&self.executable);
        self.configure_child(&mut command);
        command.current_dir(working_directory);
        command
    }

    /// The SDK a browser build runs: a copy of this one in the cache with the
    /// `wasm-tools` workload installed, made on first use. This SDK stays as
    /// Microsoft ships it, which an engine install does too.
    pub fn ensure_wasm_tools(&self, control: &DotnetSdkControl) -> Result<Self, DotnetSdkError> {
        workload::ensure_wasm_tools(self, control)
    }

    /// Return a `DotnetSdk` handle whose child processes resolve `Acacia.Sdk`
    /// from `feed_dir` inside a content-addressed private CLI home without
    /// modifying the user's real `~/.nuget` configuration or package cache.
    pub fn with_acacia_sdk_source(&self, feed_dir: &Path, version: &str) -> Result<Self, DotnetSdkError> {
        let fallback = crate::acacia_sdk::detect_host_nuget_packages_dir();
        let (sdk, _) = self.with_sdk_home(None, feed_dir, version, fallback.as_deref())?;
        Ok(sdk)
    }

    /// [`Self::with_acacia_sdk_source`] for a build of the project in
    /// `project_dir`. The NuGet configuration of the private CLI home is also
    /// written, with the same bytes, as `NuGet.Config` in `project_dir`, where
    /// NuGet finds it for a restore the engine does not start, so an IDE or a
    /// plain `dotnet restore` asks the local feed alone for an engine package
    /// too. The file is written only when its bytes would change.
    ///
    /// A `NuGet.Config` there that the engine did not generate is never
    /// written: the handle is as [`Self::with_acacia_sdk_source`] answers it,
    /// and the file is answered the first time this process meets it, for the
    /// caller to report.
    pub fn with_project_acacia_sdk_source(
        &self,
        project_dir: &Path,
        feed_dir: &Path,
        version: &str,
    ) -> Result<(Self, Option<AuthoredNugetConfig>), DotnetSdkError> {
        let fallback = crate::acacia_sdk::detect_host_nuget_packages_dir();
        let (sdk, authored) = self.with_sdk_home(Some(project_dir), feed_dir, version, fallback.as_deref())?;
        Ok((sdk, authored.and_then(AuthoredNugetConfig::once)))
    }

    pub(crate) fn with_sdk_home(
        &self,
        project_dir: Option<&Path>,
        feed_dir: &Path,
        version: &str,
        fallback: Option<&Path>,
    ) -> Result<(Self, Option<AuthoredNugetConfig>), DotnetSdkError> {
        let (sdk_home, nuget_packages, authored) =
            crate::acacia_sdk::prepare_private_sdk_home(&self.cli_home, feed_dir, version, fallback, project_dir)?;
        let sdk = Self {
            cli_home: sdk_home,
            nuget_packages: Some(nuget_packages),
            ..self.clone()
        };
        Ok((sdk, authored))
    }

    /// The private CLI home is also the child's `HOME`: .NET keeps the X509
    /// stores, their revocation list cache and NuGet's migration marker
    /// under `HOME`, which `DOTNET_CLI_HOME` does not move. The SDK's first
    /// run makes no ASP.NET development certificate.
    fn configure_child<'a>(&self, command: &'a mut Command) -> &'a mut Command {
        command
            .env("DOTNET_ROOT", &self.root)
            .env("DOTNET_HOST_PATH", &self.executable)
            .env("DOTNET_MULTILEVEL_LOOKUP", "0")
            .env("DOTNET_CLI_HOME", &self.cli_home)
            .env("HOME", &self.cli_home)
            .env("DOTNET_GENERATE_ASPNET_CERTIFICATE", "false")
            .env("DOTNET_CLI_TELEMETRY_OPTOUT", "1")
            .env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")
            .env("MSBUILDDISABLENODEREUSE", "1")
            .env("UseSharedCompilation", "false")
            .env("DOTNET_NOLOGO", "1")
            .env("DOTNET_SKIP_FIRST_TIME_EXPERIENCE", "1")
            .env("DOTNET_ADD_GLOBAL_TOOLS_TO_PATH", "0")
            .env("DOTNET_CLI_WORKLOAD_UPDATE_NOTIFY_DISABLE", "1")
            .env_remove("DOTNET_ROOT_X64")
            .env_remove("DOTNET_ROOT_X86")
            .env_remove("DOTNET_ROOT_ARM64")
            .env_remove("DOTNET_ROOT(x86)")
            .env_remove("MSBuildSDKsPath")
            .env_remove("DOTNET_MSBUILD_SDK_RESOLVER_CLI_DIR")
            .env("PATH", root_first_path(&self.root));
        if let Some(nuget_packages) = &self.nuget_packages {
            command.env("NUGET_PACKAGES", nuget_packages);
        }
        command
    }

    pub(crate) fn from_install(
        root: PathBuf,
        executable: PathBuf,
        version: String,
        host: String,
        cache_dir: PathBuf,
    ) -> Self {
        Self {
            root,
            executable,
            version,
            host,
            cli_home: cache_dir.join(install::CLI_HOME_DIRECTORY),
            cache_dir,
            nuget_packages: None,
        }
    }
}

pub fn pinned_dotnet_version() -> &'static str {
    manifest::pinned_version()
}

pub fn pinned_global_json() -> &'static str {
    manifest::pinned_global_json()
}

/// The .NET SDK the engine pins: the one inside the install this process runs
/// from, or, when that ships none, the one in the cache, downloaded on first
/// use.
pub fn ensure_pinned_dotnet_sdk(control: &DotnetSdkControl) -> Result<DotnetSdk, DotnetSdkError> {
    let (cache_root, resolved) = pinned_cache()?;
    install::ensure(&cache_root, shipped_root().as_deref(), resolved, control)
}

/// The root of the SDK [`ensure_pinned_dotnet_sdk`] would answer without a
/// download, or `None`.
pub fn find_pinned_dotnet_sdk() -> Result<Option<PathBuf>, DotnetSdkError> {
    let (cache_root, resolved) = pinned_cache()?;
    install::find(&cache_root, shipped_root().as_deref(), &resolved)
}

/// Where the install this process runs from ships its SDK, when it does.
fn shipped_root() -> Option<PathBuf> {
    InstallLayout::current()?
        .bundle()
        .map(acacia_paths::install::Bundle::dotnet_toolchain_dir)
        .filter(|root| root.is_dir())
}

fn pinned_cache() -> Result<(PathBuf, manifest::ResolvedManifest), DotnetSdkError> {
    let host = manifest::Host::detect()?;
    let resolved = manifest::load_embedded(host)?;
    let paths = AcaciaPaths::discover()?;
    let cache_root = TOOLCHAIN_CACHE_COMPONENTS
        .iter()
        .fold(paths.cache_dir().to_path_buf(), |root, component| root.join(component));
    Ok((cache_root, resolved))
}

fn root_first_path(root: &Path) -> OsString {
    let mut paths = vec![root.to_path_buf()];
    if let Some(inherited) = std::env::var_os("PATH") {
        paths.extend(std::env::split_paths(&inherited));
    }
    std::env::join_paths(paths).unwrap_or_else(|_| root.as_os_str().to_os_string())
}

pub(crate) fn write_file_atomically(path: &Path, bytes: &[u8], temporary_stem: &str) -> Result<(), DotnetSdkError> {
    let directory = path
        .parent()
        .ok_or_else(|| DotnetSdkError::InvalidInstall(format!("atomic file has no parent: {}", path.display())))?;
    let (temporary_path, mut temporary) = (0..64)
        .find_map(|_| {
            let sequence = NEXT_ATOMIC_FILE.fetch_add(1, Ordering::Relaxed);
            let temporary_path = directory.join(format!("{temporary_stem}-{}-{sequence}.tmp", std::process::id()));
            match OpenOptions::new().write(true).create_new(true).open(&temporary_path) {
                Ok(file) => Some(Ok((temporary_path, file))),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => None,
                Err(error) => Some(Err(DotnetSdkError::io(
                    "create temporary private SDK metadata",
                    temporary_path,
                    error,
                ))),
            }
        })
        .transpose()?
        .ok_or_else(|| {
            DotnetSdkError::InvalidInstall("could not allocate temporary private SDK metadata".to_owned())
        })?;
    let write_result = temporary.write_all(bytes).and_then(|()| temporary.sync_all());
    drop(temporary);
    if let Err(source) = write_result {
        let _ = std::fs::remove_file(&temporary_path);
        return Err(DotnetSdkError::io(
            "write temporary private SDK metadata",
            temporary_path,
            source,
        ));
    }
    if let Err(source) = replace_file(&temporary_path, path) {
        let _ = std::fs::remove_file(&temporary_path);
        return Err(DotnetSdkError::io(
            "publish private SDK metadata atomically",
            path,
            source,
        ));
    }
    sync_directory(directory)
        .map_err(|source| DotnetSdkError::io("sync private SDK metadata directory", directory, source))
}

#[cfg(not(windows))]
fn replace_file(source: &Path, destination: &Path) -> std::io::Result<()> {
    std::fs::rename(source, destination)
}

#[cfg(windows)]
fn replace_file(source: &Path, destination: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;

    const MOVE_FILE_REPLACE_EXISTING: u32 = 0x1;
    const MOVE_FILE_WRITE_THROUGH: u32 = 0x8;
    #[link(name = "Kernel32")]
    unsafe extern "system" {
        fn MoveFileExW(existing: *const u16, replacement: *const u16, flags: u32) -> i32;
    }
    let existing = source.as_os_str().encode_wide().chain(Some(0)).collect::<Vec<_>>();
    let replacement = destination.as_os_str().encode_wide().chain(Some(0)).collect::<Vec<_>>();
    // SAFETY: both buffers are live, NUL-terminated UTF-16 paths for the duration of the call.
    let result = unsafe {
        MoveFileExW(
            existing.as_ptr(),
            replacement.as_ptr(),
            MOVE_FILE_REPLACE_EXISTING | MOVE_FILE_WRITE_THROUGH,
        )
    };
    if result == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(unix)]
pub(crate) fn sync_directory(directory: &Path) -> std::io::Result<()> {
    std::fs::File::open(directory)?.sync_all()
}

#[cfg(not(unix))]
pub(crate) fn sync_directory(_directory: &Path) -> std::io::Result<()> {
    Ok(())
}
