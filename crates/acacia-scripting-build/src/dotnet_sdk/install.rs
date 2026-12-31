use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use acacia_file_lock::FileLock;
use sha2::{Digest, Sha256};

use super::manifest::{ResolvedManifest, encode_lower_hex};
use super::{DotnetSdk, DotnetSdkControl, DotnetSdkError, sync_directory};
use acacia_download::{
    DownloadControl, DownloadError, archive,
    download::{self, DownloadRequest, ExpectedDigest},
};

const COMPLETION_MARKER: &str = ".acacia-dotnet-sdk-complete";
pub(super) const CLI_HOME_DIRECTORY: &str = "cli-home";
const SDK_DIRECTORY: &str = "sdk";
static NEXT_TEMP_INSTALL: AtomicU64 = AtomicU64::new(1);

/// The SDK of `manifest`: `shipped`, the one inside an engine install, which
/// is never written to, repaired or replaced by a download; without one, the
/// SDK in the cache.
pub(crate) fn ensure(
    cache_root: &Path,
    shipped: Option<&Path>,
    manifest: ResolvedManifest,
    control: &DotnetSdkControl,
) -> Result<DotnetSdk, DotnetSdkError> {
    control.check()?;
    std::fs::create_dir_all(cache_root)
        .map_err(|source| DotnetSdkError::io("create .NET SDK cache", cache_root, source))?;
    let cache_root = canonicalize("canonicalize .NET SDK cache", cache_root)?;
    // Keep SDK import paths below Windows MAX_PATH without losing host isolation.
    let identity_dir = cache_root.join(cache_identity(&manifest));
    ensure_owned_directory(&identity_dir, "create .NET SDK identity directory")?;
    ensure_owned_directory(&identity_dir.join(CLI_HOME_DIRECTORY), "create private dotnet CLI home")?;
    if let Some(shipped) = shipped {
        check_shipped(shipped, &manifest)?;
        return resolved_sdk(shipped, &identity_dir, &manifest, control);
    }
    let _lock = lock(&identity_dir, control)?;

    let root = identity_dir.join(SDK_DIRECTORY);
    if let Some(installed) = installed_root(&identity_dir, &manifest) {
        match resolved_sdk(&installed, &identity_dir, &manifest, control) {
            Ok(sdk) => return Ok(sdk),
            Err(DotnetSdkError::InvalidInstall(_)) => {}
            Err(error) => return Err(error),
        }
    }

    control.check()?;
    remove_existing(&root)?;
    let download_control = DownloadControl::new(".NET SDK preparation", control.deadline, control.cancellation.clone());
    let downloaded = download::fetch(
        &DownloadRequest {
            url: &manifest.url,
            digest: ExpectedDigest::Sha512(&manifest.sha512),
            allow_loopback_http: manifest.allow_loopback_http,
            max_https_redirects: 0,
        },
        &identity_dir,
        &download_control,
    )
    .map_err(download_error)?;
    let mut temporary = TemporaryInstall::create(&identity_dir)?;
    archive::extract(downloaded.path(), manifest.format, temporary.path(), &download_control)
        .map_err(download_error)?;
    resolved_sdk(temporary.path(), &identity_dir, &manifest, control)?;
    control.check()?;
    write_completion_marker(temporary.path(), completion_marker(&manifest).as_bytes())?;
    temporary.publish(&root)?;
    resolved_sdk(&root, &identity_dir, &manifest, control)
}

/// Holds the lock of an identity directory, which every write to the SDKs in
/// it takes.
pub(super) fn lock(identity_dir: &Path, control: &DotnetSdkControl) -> Result<FileLock, DotnetSdkError> {
    let path = identity_dir.join("install.lock");
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .map_err(|source| DotnetSdkError::io("open .NET SDK install lock", &path, source))?;
    control.lock(file, &path)
}

pub(crate) fn find(
    cache_root: &Path,
    shipped: Option<&Path>,
    manifest: &ResolvedManifest,
) -> Result<Option<PathBuf>, DotnetSdkError> {
    let Some(shipped) = shipped else {
        return Ok(installed_root(&cache_root.join(cache_identity(manifest)), manifest));
    };
    check_shipped(shipped, manifest)?;
    Ok(Some(shipped.to_path_buf()))
}

fn check_shipped(shipped: &Path, manifest: &ResolvedManifest) -> Result<(), DotnetSdkError> {
    if valid_install(shipped, manifest) {
        return Ok(());
    }
    Err(DotnetSdkError::InvalidInstall(format!(
        "the engine's own .NET SDK at {} is not the complete {} it was installed with; install the engine again",
        shipped.display(),
        manifest.version
    )))
}

fn installed_root(identity_dir: &Path, manifest: &ResolvedManifest) -> Option<PathBuf> {
    let root = identity_dir.join(SDK_DIRECTORY);
    valid_install(&root, manifest).then_some(root)
}

fn download_error(error: DownloadError) -> DotnetSdkError {
    match error {
        DownloadError::Interrupted(source) => DotnetSdkError::Process(source),
        DownloadError::InvalidUrl => DotnetSdkError::Manifest("SDK download URL is outside the approved origin".into()),
        DownloadError::Network { url, source } => DotnetSdkError::Network { url, source },
        DownloadError::UnexpectedContentEncoding { url, encoding } => {
            DotnetSdkError::UnexpectedContentEncoding { url, encoding }
        }
        DownloadError::HttpStatus { url, status } => DotnetSdkError::HttpStatus { url, status },
        DownloadError::DownloadTooLarge { limit_bytes } => DotnetSdkError::DownloadTooLarge { limit_bytes },
        DownloadError::ChecksumMismatch { expected, actual, .. } => {
            DotnetSdkError::ChecksumMismatch { expected, actual }
        }
        DownloadError::Archive(source) => DotnetSdkError::Archive(source),
        DownloadError::TemporaryArchive => DotnetSdkError::InvalidInstall(error.to_string()),
        DownloadError::IO {
            operation,
            path,
            source,
        } => DotnetSdkError::io(operation, path, source),
    }
}

/// The name of an SDK's directory in the cache: the first 8 bytes of a digest, since every path
/// below it has to fit in Windows' MAX_PATH.
pub(super) fn cache_identity(manifest: &ResolvedManifest) -> String {
    let digest = Sha256::digest(format!("{}:{}", manifest.identity_sha256, manifest.host.as_str()));
    encode_lower_hex(&digest[..8])
}

fn valid_install(root: &Path, manifest: &ResolvedManifest) -> bool {
    if std::fs::symlink_metadata(root)
        .ok()
        .is_none_or(|metadata| !metadata.is_dir() || metadata.file_type().is_symlink())
    {
        return false;
    }
    let marker_path = root.join(COMPLETION_MARKER);
    std::fs::read(marker_path).ok().as_deref() == Some(completion_marker(manifest).as_bytes())
        && root.join(manifest.host.executable_name()).is_file()
        && root.join("sdk").join(&manifest.version).join("dotnet.dll").is_file()
        && hostfxr_path(root, manifest.host.as_str()).is_ok()
}

fn validate_install(root: &Path, manifest: &ResolvedManifest) -> Result<(), DotnetSdkError> {
    let executable = root.join(manifest.host.executable_name());
    if !executable.is_file() {
        return Err(DotnetSdkError::InvalidInstall(format!(
            "archive omitted {}",
            executable.display()
        )));
    }
    let sdk_anchor = root.join("sdk").join(&manifest.version).join("dotnet.dll");
    if !sdk_anchor.is_file() {
        return Err(DotnetSdkError::InvalidInstall(format!(
            "archive omitted {}",
            sdk_anchor.display()
        )));
    }
    hostfxr_path(root, manifest.host.as_str())?;
    Ok(())
}

pub(super) fn hostfxr_path(root: &Path, host: &str) -> Result<PathBuf, DotnetSdkError> {
    let library_name = if host.starts_with("win-") {
        "hostfxr.dll"
    } else if host.starts_with("osx-") {
        "libhostfxr.dylib"
    } else {
        "libhostfxr.so"
    };
    let directory = root.join("host").join("fxr");
    let entries = std::fs::read_dir(&directory)
        .map_err(|source| DotnetSdkError::io("read SDK hostfxr directory", &directory, source))?;
    let mut candidates = Vec::new();
    for entry in entries {
        let entry =
            entry.map_err(|source| DotnetSdkError::io("read SDK hostfxr directory entry", &directory, source))?;
        let file_type = entry
            .file_type()
            .map_err(|source| DotnetSdkError::io("inspect SDK hostfxr directory entry", entry.path(), source))?;
        if file_type.is_dir() {
            let candidate = entry.path().join(library_name);
            if candidate.is_file() {
                candidates.push(candidate);
            }
        }
    }
    candidates.sort();
    if candidates.len() != 1 {
        return Err(DotnetSdkError::InvalidInstall(format!(
            "private SDK must contain exactly one {library_name}, found {}",
            candidates.len()
        )));
    }
    let canonical_root = canonicalize("canonicalize .NET SDK root", root)?;
    let candidate = canonicalize("canonicalize private hostfxr", &candidates[0])?;
    if !candidate.starts_with(canonical_root) {
        return Err(DotnetSdkError::InvalidInstall(
            "private hostfxr escapes the SDK root".to_owned(),
        ));
    }
    Ok(candidate)
}

fn resolved_sdk(
    root: &Path,
    identity_dir: &Path,
    manifest: &ResolvedManifest,
    control: &DotnetSdkControl,
) -> Result<DotnetSdk, DotnetSdkError> {
    validate_install(root, manifest)?;
    let canonical_root = canonicalize("canonicalize .NET SDK root", root)?;
    let executable = canonicalize(
        "canonicalize dotnet executable",
        &root.join(manifest.host.executable_name()),
    )?;
    let sdk_anchor = canonicalize(
        "canonicalize .NET SDK anchor",
        &root.join("sdk").join(&manifest.version).join("dotnet.dll"),
    )?;
    let cache_dir = canonicalize("canonicalize .NET SDK identity directory", identity_dir)?;
    if !executable.starts_with(&canonical_root) || !sdk_anchor.starts_with(&canonical_root) {
        return Err(DotnetSdkError::InvalidInstall(
            "SDK executable or version anchor escapes the private root".to_owned(),
        ));
    }
    let sdk = DotnetSdk::from_install(
        canonical_root,
        executable,
        manifest.version.clone(),
        manifest.host.as_str().to_owned(),
        cache_dir,
    );
    verify_reported_version(&sdk, control)?;
    Ok(sdk)
}

fn verify_reported_version(sdk: &DotnetSdk, control: &DotnetSdkControl) -> Result<(), DotnetSdkError> {
    let output = acacia_process_supervisor::run_captured(
        sdk.command_in(sdk.root()).arg("--version"),
        "verify private .NET SDK version",
        control.deadline,
        &|| control.canceled(),
        &[],
    )?;
    let reported = String::from_utf8_lossy(&output.stdout);
    if !output.status.success() || reported.trim() != sdk.version() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(DotnetSdkError::InvalidInstall(format!(
            "private dotnet --version must report {}, status {}, stdout {:?}, stderr {:?}",
            sdk.version(),
            output.status,
            reported.trim(),
            stderr.trim(),
        )));
    }
    Ok(())
}

fn canonicalize(operation: &'static str, path: &Path) -> Result<PathBuf, DotnetSdkError> {
    dunce::canonicalize(path).map_err(|source| DotnetSdkError::io(operation, path, source))
}

fn ensure_owned_directory(path: &Path, operation: &'static str) -> Result<(), DotnetSdkError> {
    match std::fs::create_dir(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            let metadata =
                std::fs::symlink_metadata(path).map_err(|source| DotnetSdkError::io(operation, path, source))?;
            if metadata.is_dir() && !metadata.file_type().is_symlink() {
                Ok(())
            } else {
                Err(DotnetSdkError::InvalidInstall(format!(
                    "private SDK cache component is not a real directory: {}",
                    path.display()
                )))
            }
        }
        Err(source) => Err(DotnetSdkError::io(operation, path, source)),
    }
}

const SDK_INSTALL_MARKER_SCHEMA: u32 = 0;

fn completion_marker(manifest: &ResolvedManifest) -> String {
    format!(
        "schema={SDK_INSTALL_MARKER_SCHEMA}\nsdk_version={}\nhost={}\nmanifest_sha256={}\narchive_sha512={}\n",
        manifest.version,
        manifest.host.as_str(),
        manifest.identity_sha256,
        manifest.sha512
    )
}

fn write_completion_marker(root: &Path, bytes: &[u8]) -> Result<(), DotnetSdkError> {
    let path = root.join(COMPLETION_MARKER);
    let mut marker = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|source| DotnetSdkError::io("create SDK completion marker", &path, source))?;
    marker
        .write_all(bytes)
        .map_err(|source| DotnetSdkError::io("write SDK completion marker", &path, source))?;
    marker
        .sync_all()
        .map_err(|source| DotnetSdkError::io("sync SDK completion marker", &path, source))
}

pub(super) fn remove_existing(path: &Path) -> Result<(), DotnetSdkError> {
    let Ok(metadata) = std::fs::symlink_metadata(path) else {
        return Ok(());
    };
    if metadata.is_dir() && !metadata.file_type().is_symlink() {
        std::fs::remove_dir_all(path).map_err(|source| DotnetSdkError::io("remove invalid SDK directory", path, source))
    } else {
        std::fs::remove_file(path).map_err(|source| DotnetSdkError::io("remove invalid SDK path", path, source))
    }
}

pub(super) struct TemporaryInstall {
    path: Option<PathBuf>,
}

impl TemporaryInstall {
    pub(super) fn create(parent: &Path) -> Result<Self, DotnetSdkError> {
        for _ in 0..64 {
            let sequence = NEXT_TEMP_INSTALL.fetch_add(1, Ordering::Relaxed);
            let path = parent.join(format!(
                ".acacia-dotnet-sdk-install-{}-{sequence}.tmp",
                std::process::id()
            ));
            match std::fs::create_dir(&path) {
                Ok(()) => return Ok(Self { path: Some(path) }),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(source) => {
                    return Err(DotnetSdkError::io("create temporary SDK directory", path, source));
                }
            }
        }
        Err(DotnetSdkError::InvalidInstall(
            "could not allocate a unique temporary SDK directory".to_owned(),
        ))
    }

    pub(super) fn path(&self) -> &Path {
        self.path.as_deref().expect("live temporary SDK install has a path")
    }

    pub(super) fn publish(&mut self, destination: &Path) -> Result<(), DotnetSdkError> {
        let source = self.path.take().expect("live temporary SDK install has a path");
        if let Err(error) = sync_directory(&source) {
            let error_path = source.clone();
            self.path = Some(source);
            return Err(DotnetSdkError::io("sync staged .NET SDK directory", error_path, error));
        }
        if let Err(error) = std::fs::rename(&source, destination) {
            self.path = Some(source);
            return Err(DotnetSdkError::io("publish .NET SDK atomically", destination, error));
        }
        let parent = destination.parent().ok_or_else(|| {
            DotnetSdkError::InvalidInstall(format!("published SDK has no parent: {}", destination.display()))
        })?;
        sync_directory(parent).map_err(|source| DotnetSdkError::io("sync published SDK directory", parent, source))
    }
}

impl Drop for TemporaryInstall {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            let _ = std::fs::remove_dir_all(path);
        }
    }
}

#[cfg(test)]
pub(super) fn marker_for(manifest: &ResolvedManifest) -> String {
    completion_marker(manifest)
}

#[cfg(test)]
pub(super) fn resolve_for_test(
    root: &Path,
    identity_dir: &Path,
    manifest: &ResolvedManifest,
    control: &DotnetSdkControl,
) -> Result<DotnetSdk, DotnetSdkError> {
    resolved_sdk(root, identity_dir, manifest, control)
}
