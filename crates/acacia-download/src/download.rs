use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use sha2::{Digest, Sha256, Sha512};
use ureq::http::header::{ACCEPT_ENCODING, CONTENT_ENCODING, CONTENT_LENGTH};

use super::download_transport::{BodyIdleTimeout, DownloadConnector};
use super::{DownloadControl, DownloadError};

const MAX_ARCHIVE_BYTES: u64 = 1024 * 1024 * 1024;
const IO_CHUNK_BYTES: usize = 64 * 1024;
const SETUP_TIMEOUT: Duration = Duration::from_secs(20);
const IDLE_TIMEOUT: Duration = Duration::from_secs(60);
const TOTAL_TIMEOUT: Duration = Duration::from_secs(30 * 60);
static NEXT_TEMP_ARCHIVE: AtomicU64 = AtomicU64::new(1);

/// A pinned archive digest in lowercase hexadecimal.
#[derive(Clone, Copy, Debug)]
pub enum ExpectedDigest<'a> {
    Sha256(&'a str),
    Sha512(&'a str),
}

/// A caller-selected archive source and its transport policy.
#[derive(Clone, Copy, Debug)]
pub struct DownloadRequest<'a> {
    pub url: &'a str,
    pub digest: ExpectedDigest<'a>,
    pub allow_loopback_http: bool,
    pub max_https_redirects: u32,
}

/// A verified temporary archive whose file is removed when dropped.
#[derive(Debug)]
pub struct DownloadedArchive {
    path: PathBuf,
}

impl DownloadedArchive {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for DownloadedArchive {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

pub fn fetch(
    request: &DownloadRequest<'_>,
    directory: &Path,
    control: &DownloadControl,
) -> Result<DownloadedArchive, DownloadError> {
    fetch_with_idle_timeout(request, directory, control, IDLE_TIMEOUT)
}

/// Downloads the archive, waiting at most `idle_timeout` for more body bytes.
pub(super) fn fetch_with_idle_timeout(
    request: &DownloadRequest<'_>,
    directory: &Path,
    control: &DownloadControl,
    idle_timeout: Duration,
) -> Result<DownloadedArchive, DownloadError> {
    control.check()?;
    let https = validate_download_url(request)?;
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
        .https_only(https)
        .max_redirects(if https { request.max_https_redirects } else { 0 })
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
        .get(request.url)
        .header(ACCEPT_ENCODING, "identity")
        .call()
        .map_err(|error| {
            control.check().err().unwrap_or_else(|| DownloadError::Network {
                url: request.url.to_owned(),
                detail: error.to_string(),
            })
        })?;
    body_idle.arm();
    let status = response.status().as_u16();
    if status != 200 {
        return Err(DownloadError::HttpStatus {
            url: request.url.to_owned(),
            status,
        });
    }
    validate_response_headers(&response, request.url)?;
    if response
        .headers()
        .get(CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
        .is_some_and(|length| length > MAX_ARCHIVE_BYTES)
    {
        return Err(DownloadError::DownloadTooLarge {
            limit_bytes: MAX_ARCHIVE_BYTES,
        });
    }

    let (archive, mut file) = create_temp_archive(directory)?;
    let (actual, expected, algorithm) = match request.digest {
        ExpectedDigest::Sha256(expected) => (
            stream_archive::<Sha256>(&mut response, &mut file, control)?,
            expected,
            "SHA-256",
        ),
        ExpectedDigest::Sha512(expected) => (
            stream_archive::<Sha512>(&mut response, &mut file, control)?,
            expected,
            "SHA-512",
        ),
    };
    file.flush()
        .map_err(|source| DownloadError::io("flush archive", archive.path(), source))?;
    file.sync_all()
        .map_err(|source| DownloadError::io("sync archive", archive.path(), source))?;
    drop(file);
    if actual != expected {
        return Err(DownloadError::ChecksumMismatch {
            algorithm,
            expected: expected.to_owned(),
            actual,
        });
    }
    Ok(archive)
}

fn validate_download_url(request: &DownloadRequest<'_>) -> Result<bool, DownloadError> {
    if request.url.starts_with("https://") {
        return Ok(true);
    }
    if request.allow_loopback_http
        && (request.url.starts_with("http://127.0.0.1:") || request.url.starts_with("http://[::1]:"))
    {
        let uri = request
            .url
            .parse::<ureq::http::Uri>()
            .map_err(|_| DownloadError::InvalidUrl)?;
        if matches!(uri.host(), Some("127.0.0.1" | "[::1]"))
            && uri
                .authority()
                .is_some_and(|authority| !authority.as_str().contains('@'))
        {
            return Ok(false);
        }
    }
    Err(DownloadError::InvalidUrl)
}

fn validate_response_headers(response: &ureq::http::Response<ureq::Body>, url: &str) -> Result<(), DownloadError> {
    if let Some(encoding) = response
        .headers()
        .get(CONTENT_ENCODING)
        .and_then(|value| value.to_str().ok())
        && encoding != "identity"
    {
        return Err(DownloadError::Network {
            url: url.to_owned(),
            detail: format!("unexpected content encoding {encoding}"),
        });
    }
    Ok(())
}

fn stream_archive<D: Digest>(
    response: &mut ureq::http::Response<ureq::Body>,
    destination: &mut File,
    control: &DownloadControl,
) -> Result<String, DownloadError> {
    let mut reader = response.body_mut().as_reader();
    let mut hasher = D::new();
    let mut total = 0_u64;
    let mut chunk = [0_u8; IO_CHUNK_BYTES];
    loop {
        control.check()?;
        let count = reader.read(&mut chunk).map_err(|source| {
            control
                .check()
                .err()
                .unwrap_or_else(|| DownloadError::io("read download", "<network>", source))
        })?;
        if count == 0 {
            break;
        }
        total = total.checked_add(count as u64).ok_or(DownloadError::DownloadTooLarge {
            limit_bytes: MAX_ARCHIVE_BYTES,
        })?;
        if total > MAX_ARCHIVE_BYTES {
            return Err(DownloadError::DownloadTooLarge {
                limit_bytes: MAX_ARCHIVE_BYTES,
            });
        }
        destination
            .write_all(&chunk[..count])
            .map_err(|source| DownloadError::io("write archive", "<temporary>", source))?;
        hasher.update(&chunk[..count]);
    }
    Ok(encode_lower_hex(&hasher.finalize()))
}

fn create_temp_archive(directory: &Path) -> Result<(DownloadedArchive, File), DownloadError> {
    for _ in 0..64 {
        let sequence = NEXT_TEMP_ARCHIVE.fetch_add(1, Ordering::Relaxed);
        let path = directory.join(format!(".acacia-download-{}-{sequence}.tmp", std::process::id()));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((DownloadedArchive { path }, file)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(source) => {
                return Err(DownloadError::io("create temporary archive", path, source));
            }
        }
    }
    Err(DownloadError::TemporaryArchive)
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
fn sha512(bytes: &[u8]) -> String {
    encode_lower_hex(&Sha512::digest(bytes))
}

#[cfg(test)]
#[path = "tests/download.rs"]
mod tests;
