use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use sha2::{Digest, Sha512};
use ureq::http::header::{ACCEPT_ENCODING, CONTENT_ENCODING, CONTENT_LENGTH};

use super::download_transport::{BodyIdleTimeout, DownloadConnector};
use super::manifest::ResolvedManifest;
use super::{DotnetSdkControl, DotnetSdkError};

const MAX_ARCHIVE_BYTES: u64 = 1024 * 1024 * 1024;
const IO_CHUNK_BYTES: usize = 64 * 1024;
const SETUP_TIMEOUT: Duration = Duration::from_secs(20);
const IDLE_TIMEOUT: Duration = Duration::from_secs(60);
const TOTAL_TIMEOUT: Duration = Duration::from_secs(30 * 60);
static NEXT_TEMP_ARCHIVE: AtomicU64 = AtomicU64::new(1);

pub(crate) struct DownloadedArchive {
    path: PathBuf,
}

impl DownloadedArchive {
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for DownloadedArchive {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

pub(crate) fn fetch(
    manifest: &ResolvedManifest,
    directory: &Path,
    control: &DotnetSdkControl,
) -> Result<DownloadedArchive, DotnetSdkError> {
    fetch_with_idle_timeout(manifest, directory, control, IDLE_TIMEOUT)
}

/// Downloads the archive, waiting at most `idle_timeout` for more body bytes.
pub(super) fn fetch_with_idle_timeout(
    manifest: &ResolvedManifest,
    directory: &Path,
    control: &DotnetSdkControl,
    idle_timeout: Duration,
) -> Result<DownloadedArchive, DotnetSdkError> {
    control.check()?;
    validate_download_url(manifest)?;
    let total_timeout = control.deadline.map_or(TOTAL_TIMEOUT, |end| {
        TOTAL_TIMEOUT.min(end.saturating_duration_since(std::time::Instant::now()))
    });
    // No receive-body timeout: ureq would apply it to the whole body. The
    // transport bounds each body wait by the idle timeout instead.
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(total_timeout))
        .timeout_resolve(Some(SETUP_TIMEOUT))
        .timeout_connect(Some(SETUP_TIMEOUT))
        .timeout_send_body(Some(SETUP_TIMEOUT))
        .max_redirects(0)
        .http_status_as_error(false)
        .build();
    let body_idle = BodyIdleTimeout::new(idle_timeout);
    let agent = ureq::Agent::with_parts(
        config,
        DownloadConnector {
            control: control.clone(),
            body_idle: body_idle.clone(),
        },
        ureq::unversioned::resolver::DefaultResolver::default(),
    );
    let mut response = agent
        .get(&manifest.url)
        .header(ACCEPT_ENCODING, "identity")
        .call()
        .map_err(|error| {
            control
                .check()
                .err()
                .unwrap_or_else(|| DotnetSdkError::Network {
                    url: manifest.url.clone(),
                    detail: error.to_string(),
                })
        })?;
    body_idle.arm();
    let status = response.status().as_u16();
    if status != 200 {
        return Err(DotnetSdkError::HttpStatus {
            url: manifest.url.clone(),
            status,
        });
    }
    validate_response_headers(&response, &manifest.url)?;
    if response
        .headers()
        .get(CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
        .is_some_and(|length| length > MAX_ARCHIVE_BYTES)
    {
        return Err(DotnetSdkError::DownloadTooLarge {
            limit_bytes: MAX_ARCHIVE_BYTES,
        });
    }

    let (archive, mut file) = create_temp_archive(directory)?;
    let actual = stream_archive(response.body_mut().as_reader(), &mut file, control)?;
    file.flush()
        .map_err(|source| DotnetSdkError::io("flush SDK archive", archive.path(), source))?;
    file.sync_all()
        .map_err(|source| DotnetSdkError::io("sync SDK archive", archive.path(), source))?;
    drop(file);
    if actual != manifest.sha512 {
        return Err(DotnetSdkError::ChecksumMismatch {
            expected: manifest.sha512.clone(),
            actual,
        });
    }
    Ok(archive)
}

fn validate_download_url(manifest: &ResolvedManifest) -> Result<(), DotnetSdkError> {
    if manifest
        .url
        .starts_with("https://builds.dotnet.microsoft.com/")
    {
        return Ok(());
    }
    if manifest.allow_loopback_http
        && (manifest.url.starts_with("http://127.0.0.1:")
            || manifest.url.starts_with("http://[::1]:"))
    {
        return Ok(());
    }
    Err(DotnetSdkError::Manifest(
        "SDK download URL is outside the approved origin".to_owned(),
    ))
}

fn validate_response_headers(
    response: &ureq::http::Response<ureq::Body>,
    url: &str,
) -> Result<(), DotnetSdkError> {
    if let Some(encoding) = response
        .headers()
        .get(CONTENT_ENCODING)
        .and_then(|value| value.to_str().ok())
    {
        if encoding != "identity" {
            return Err(DotnetSdkError::Network {
                url: url.to_owned(),
                detail: format!("unexpected content encoding {encoding}"),
            });
        }
    }
    Ok(())
}

fn stream_archive(
    mut reader: impl Read,
    destination: &mut File,
    control: &DotnetSdkControl,
) -> Result<String, DotnetSdkError> {
    let mut hasher = Sha512::new();
    let mut total = 0_u64;
    let mut chunk = [0_u8; IO_CHUNK_BYTES];
    loop {
        control.check()?;
        let count = reader.read(&mut chunk).map_err(|source| {
            control
                .check()
                .err()
                .unwrap_or_else(|| DotnetSdkError::io("read SDK download", "<network>", source))
        })?;
        if count == 0 {
            break;
        }
        total = total
            .checked_add(count as u64)
            .ok_or(DotnetSdkError::DownloadTooLarge {
                limit_bytes: MAX_ARCHIVE_BYTES,
            })?;
        if total > MAX_ARCHIVE_BYTES {
            return Err(DotnetSdkError::DownloadTooLarge {
                limit_bytes: MAX_ARCHIVE_BYTES,
            });
        }
        destination
            .write_all(&chunk[..count])
            .map_err(|source| DotnetSdkError::io("write SDK archive", "<temporary>", source))?;
        hasher.update(&chunk[..count]);
    }
    Ok(encode_lower_hex(&hasher.finalize()))
}

fn create_temp_archive(directory: &Path) -> Result<(DownloadedArchive, File), DotnetSdkError> {
    for _ in 0..64 {
        let sequence = NEXT_TEMP_ARCHIVE.fetch_add(1, Ordering::Relaxed);
        let path = directory.join(format!(
            ".acacia-dotnet-sdk-archive-{}-{sequence}.tmp",
            std::process::id()
        ));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((DownloadedArchive { path }, file)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(source) => {
                return Err(DotnetSdkError::io(
                    "create temporary SDK archive",
                    path,
                    source,
                ));
            }
        }
    }
    Err(DotnetSdkError::InvalidInstall(
        "could not allocate a unique temporary SDK archive".to_owned(),
    ))
}

fn encode_lower_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut encoded = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        encoded.push(HEX[(byte >> 4) as usize] as char);
        encoded.push(HEX[(byte & 0x0f) as usize] as char);
    }
    encoded
}

#[cfg(test)]
pub(super) fn sha512(bytes: &[u8]) -> String {
    encode_lower_hex(&Sha512::digest(bytes))
}
