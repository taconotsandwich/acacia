use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use acacia_download::{
    DownloadControl, DownloadError, archive,
    download::{self, DownloadRequest, ExpectedDigest},
};

use super::tool::{HostArchive, NextestToolError, PinnedNextest, pinned_version, valid_candidate, verify_binary};

#[derive(Default)]
pub(super) struct InstallControl<'a> {
    pub(super) deadline: Option<Instant>,
    pub(super) canceled: Option<&'a Arc<AtomicBool>>,
}

impl InstallControl<'_> {
    pub(super) fn canceled(&self) -> bool {
        self.canceled.is_some_and(|flag| flag.load(Ordering::Acquire))
    }
}

const STAGING_PREFIX: &str = ".nextest-install-";

pub(super) fn ensure(
    binary: &Path,
    host: &HostArchive,
    offline: bool,
    control: &InstallControl<'_>,
) -> Result<PinnedNextest, NextestToolError> {
    const DESCRIPTION: &str = "install pinned cargo-nextest";
    acacia_process_supervisor::check_cancellation(DESCRIPTION, control.deadline, &|| control.canceled())
        .map_err(NextestToolError::Interrupted)?;
    let io_error = |source: io::Error| NextestToolError::InstallIo {
        binary: binary.to_path_buf(),
        source,
    };
    let directory = binary.parent().expect("managed nextest binary has a cache directory");
    fs::create_dir_all(directory).map_err(io_error)?;
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(directory.join("install.lock"))
        .map_err(io_error)?;
    let _locked = acacia_process_supervisor::lock_file(lock, DESCRIPTION, control.deadline, &|| control.canceled())
        .map_err(|source| {
            use acacia_process_supervisor::ProcessRunErrorKind;
            match source.kind {
                ProcessRunErrorKind::Canceled | ProcessRunErrorKind::Deadline => NextestToolError::Interrupted(source),
                _ => NextestToolError::InstallLock {
                    binary: binary.to_path_buf(),
                    source,
                },
            }
        })?;

    if binary.is_file()
        && let Some(resolved) = valid_candidate(binary, "managed nextest cache", control)?
    {
        return Ok(resolved);
    }
    if offline {
        return Err(NextestToolError::OfflineDownloadsDisabled {
            binary: binary.to_path_buf(),
        });
    }

    for entry in fs::read_dir(directory).map_err(io_error)? {
        let entry = entry.map_err(io_error)?;
        if entry.file_name().to_string_lossy().starts_with(STAGING_PREFIX)
            && entry.file_type().map_err(io_error)?.is_dir()
        {
            fs::remove_dir_all(entry.path()).map_err(io_error)?;
        }
    }
    let staging = tempfile::Builder::new()
        .prefix(STAGING_PREFIX)
        .tempdir_in(directory)
        .map_err(io_error)?;
    let contents = staging.path().join("contents");
    fs::create_dir(&contents).map_err(io_error)?;
    eprintln!("Downloading pinned cargo-nextest {}", pinned_version());
    let download_control = DownloadControl::new(DESCRIPTION, control.deadline, control.canceled.cloned());
    let download_error = |source: DownloadError| match source {
        DownloadError::Interrupted(source) => NextestToolError::Interrupted(source),
        source => NextestToolError::InstallDownload {
            binary: binary.to_path_buf(),
            source,
        },
    };
    let archive = download::fetch(
        &DownloadRequest {
            url: &host.url,
            digest: ExpectedDigest::Sha256(host.sha256),
            allow_loopback_http: host.allow_loopback_http,
            max_https_redirects: 5,
        },
        staging.path(),
        &download_control,
    )
    .map_err(download_error)?;
    archive::extract(
        archive.path(),
        archive::ArchiveFormat::TarGz,
        &contents,
        &download_control,
    )
    .map_err(download_error)?;

    let name = binary.file_name().expect("managed nextest binary has a file name");
    let staged = contents.join(name);
    let mut entries = fs::read_dir(&contents).map_err(io_error)?;
    let first = entries.next().transpose().map_err(io_error)?;
    let extra = entries.next().transpose().map_err(io_error)?;
    if first.is_none_or(|entry| entry.file_name() != name) || extra.is_some() || !staged.is_file() {
        return Err(NextestToolError::UnexpectedArchiveLayout {
            binary: binary.to_path_buf(),
            expected_name: name.to_os_string(),
        });
    }
    make_executable(&staged).map_err(io_error)?;
    verify_binary(&staged, "downloaded cargo-nextest", control)?;
    File::options()
        .write(true)
        .open(&staged)
        .and_then(|file| file.sync_all())
        .map_err(io_error)?;
    acacia_process_supervisor::check_cancellation(DESCRIPTION, control.deadline, &|| control.canceled())
        .map_err(NextestToolError::Interrupted)?;
    fs::rename(&staged, binary).map_err(io_error)?;
    verify_binary(binary, "managed nextest cache", control)
}

#[cfg(unix)]
fn make_executable(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
}

#[cfg(not(unix))]
fn make_executable(_path: &Path) -> io::Result<()> {
    Ok(())
}
