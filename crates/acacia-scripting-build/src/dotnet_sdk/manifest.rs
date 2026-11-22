use std::collections::BTreeSet;
use std::sync::OnceLock;

#[cfg(feature = "dotnet-sdk-acceptance")]
use std::path::{Path, PathBuf};
#[cfg(any(test, feature = "dotnet-sdk-acceptance"))]
use std::str::FromStr;

use serde::Deserialize;
use sha2::{Digest, Sha256};
#[cfg(any(test, feature = "dotnet-sdk-acceptance"))]
use ureq::http::Uri;

use super::DotnetSdkError;

const MANIFEST_BYTES: &[u8] = include_bytes!("../../dotnet-sdk.toml");
const GLOBAL_JSON: &str = include_str!("../../../../global.json");
const SUPPORTED_HOSTS: [&str; 6] = [
    "linux-arm64",
    "linux-x64",
    "osx-arm64",
    "osx-x64",
    "win-arm64",
    "win-x64",
];

#[cfg(feature = "dotnet-sdk-acceptance")]
const ACCEPTANCE_SPEC_ENV: &str = "ACACIA_ACCEPTANCE_DOTNET_SDK_SPEC";
#[cfg(feature = "dotnet-sdk-acceptance")]
const ACCEPTANCE_CACHE_ENV: &str = "ACACIA_ACCEPTANCE_DOTNET_SDK_CACHE";

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum ArchiveFormat {
    TarGz,
    Zip,
}

impl ArchiveFormat {
    fn extension(self) -> &'static str {
        match self {
            Self::TarGz => "tar.gz",
            Self::Zip => "zip",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Host(String);

impl Host {
    pub(crate) fn detect() -> Result<Self, DotnetSdkError> {
        Self::from_os_arch(std::env::consts::OS, std::env::consts::ARCH)
    }

    pub(crate) fn from_os_arch(os: &str, arch: &str) -> Result<Self, DotnetSdkError> {
        let os_component = match os {
            "linux" => "linux",
            "macos" => "osx",
            "windows" => "win",
            _ => {
                return Err(DotnetSdkError::UnsupportedHost {
                    os: os.to_owned(),
                    arch: arch.to_owned(),
                });
            }
        };
        let arch_component = match arch {
            "x86_64" => "x64",
            "aarch64" => "arm64",
            _ => {
                return Err(DotnetSdkError::UnsupportedHost {
                    os: os.to_owned(),
                    arch: arch.to_owned(),
                });
            }
        };
        Ok(Self(format!("{os_component}-{arch_component}")))
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }

    pub(crate) fn executable_name(&self) -> &'static str {
        if self.0.starts_with("win-") {
            "dotnet.exe"
        } else {
            "dotnet"
        }
    }

    fn archive_format(&self) -> ArchiveFormat {
        if self.0.starts_with("win-") {
            ArchiveFormat::Zip
        } else {
            ArchiveFormat::TarGz
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct ResolvedManifest {
    pub(crate) version: String,
    pub(crate) host: Host,
    pub(crate) format: ArchiveFormat,
    pub(crate) url: String,
    pub(crate) sha512: String,
    pub(crate) identity_sha256: String,
    pub(crate) allow_loopback_http: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ManifestFile {
    schema: u32,
    sdk_version: String,
    archives: Vec<ArchiveFile>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ArchiveFile {
    host: String,
    format: ArchiveFormat,
    url: String,
    sha512: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct GlobalJson {
    sdk: GlobalSdk,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct GlobalSdk {
    version: String,
    #[serde(rename = "rollForward")]
    roll_forward: String,
    #[serde(rename = "allowPrerelease")]
    allow_prerelease: bool,
}

pub(crate) fn pinned_version() -> &'static str {
    static VERSION: OnceLock<String> = OnceLock::new();
    VERSION
        .get_or_init(|| {
            let parsed: GlobalJson =
                serde_json::from_str(GLOBAL_JSON).expect("checked-in global.json must parse");
            parsed.sdk.version
        })
        .as_str()
}

pub(crate) const fn pinned_global_json() -> &'static str {
    GLOBAL_JSON
}

pub(crate) fn load_embedded(host: Host) -> Result<ResolvedManifest, DotnetSdkError> {
    load_bytes(MANIFEST_BYTES, host, ManifestPolicy::Official)
}

#[cfg(feature = "dotnet-sdk-acceptance")]
pub(crate) struct AcceptanceRequest {
    pub(crate) spec_path: PathBuf,
    pub(crate) cache_root: PathBuf,
}

#[cfg(feature = "dotnet-sdk-acceptance")]
pub(crate) fn acceptance_request() -> Result<Option<AcceptanceRequest>, DotnetSdkError> {
    let spec = std::env::var_os(ACCEPTANCE_SPEC_ENV);
    let cache = std::env::var_os(ACCEPTANCE_CACHE_ENV);
    match (spec, cache) {
        (None, None) => Ok(None),
        (Some(spec), Some(cache)) if !spec.is_empty() && !cache.is_empty() => {
            Ok(Some(AcceptanceRequest {
                spec_path: PathBuf::from(spec),
                cache_root: PathBuf::from(cache),
            }))
        }
        _ => Err(DotnetSdkError::Manifest(format!(
            "{ACCEPTANCE_SPEC_ENV} and {ACCEPTANCE_CACHE_ENV} must be set together"
        ))),
    }
}

#[cfg(feature = "dotnet-sdk-acceptance")]
pub(crate) fn load_acceptance(path: &Path) -> Result<ResolvedManifest, DotnetSdkError> {
    let bytes = std::fs::read(path)
        .map_err(|source| DotnetSdkError::io("read acceptance SDK manifest", path, source))?;
    load_bytes(&bytes, Host::detect()?, ManifestPolicy::AcceptanceLoopback)
}

#[derive(Clone, Copy)]
enum ManifestPolicy {
    Official,
    #[cfg(any(test, feature = "dotnet-sdk-acceptance"))]
    AcceptanceLoopback,
}

fn load_bytes(
    bytes: &[u8],
    host: Host,
    policy: ManifestPolicy,
) -> Result<ResolvedManifest, DotnetSdkError> {
    validate_global_json()?;
    let source = std::str::from_utf8(bytes)
        .map_err(|error| DotnetSdkError::Manifest(format!("manifest is not UTF-8: {error}")))?;
    let parsed: ManifestFile = toml::from_str(source)
        .map_err(|error| DotnetSdkError::Manifest(format!("TOML parse failed: {error}")))?;
    if parsed.schema != 1 {
        return Err(DotnetSdkError::Manifest(format!(
            "schema must be 1, found {}",
            parsed.schema
        )));
    }
    if parsed.sdk_version != pinned_version() {
        return Err(DotnetSdkError::Manifest(format!(
            "SDK version {} does not match global.json {}",
            parsed.sdk_version,
            pinned_version()
        )));
    }
    validate_archive_set(&parsed.archives, policy)?;
    for archive in &parsed.archives {
        validate_archive(&parsed.sdk_version, archive, policy)?;
    }
    let archive = parsed
        .archives
        .into_iter()
        .find(|archive| archive.host == host.as_str())
        .ok_or_else(|| {
            DotnetSdkError::Manifest(format!("manifest has no {} archive", host.as_str()))
        })?;
    Ok(ResolvedManifest {
        version: parsed.sdk_version,
        host,
        format: archive.format,
        url: archive.url,
        sha512: archive.sha512,
        identity_sha256: encode_lower_hex(&Sha256::digest(bytes)),
        allow_loopback_http: policy_allows_loopback(policy),
    })
}

fn policy_allows_loopback(policy: ManifestPolicy) -> bool {
    match policy {
        ManifestPolicy::Official => false,
        #[cfg(any(test, feature = "dotnet-sdk-acceptance"))]
        ManifestPolicy::AcceptanceLoopback => true,
    }
}

fn validate_global_json() -> Result<(), DotnetSdkError> {
    let parsed: GlobalJson = serde_json::from_str(GLOBAL_JSON)
        .map_err(|error| DotnetSdkError::Manifest(format!("global.json parse failed: {error}")))?;
    if parsed.sdk.roll_forward != "disable" || parsed.sdk.allow_prerelease {
        return Err(DotnetSdkError::Manifest(
            "global.json must disable roll-forward and prerelease SDKs".to_owned(),
        ));
    }
    Ok(())
}

fn validate_archive_set(
    archives: &[ArchiveFile],
    policy: ManifestPolicy,
) -> Result<(), DotnetSdkError> {
    let hosts = archives
        .iter()
        .map(|archive| archive.host.as_str())
        .collect::<BTreeSet<_>>();
    if hosts.len() != archives.len() {
        return Err(DotnetSdkError::Manifest(
            "archive hosts must be unique".to_owned(),
        ));
    }
    if matches!(policy, ManifestPolicy::Official)
        && hosts != SUPPORTED_HOSTS.into_iter().collect::<BTreeSet<_>>()
    {
        return Err(DotnetSdkError::Manifest(format!(
            "official manifest must contain exactly {}",
            SUPPORTED_HOSTS.join(", ")
        )));
    }
    if archives.is_empty() {
        return Err(DotnetSdkError::Manifest(
            "manifest must contain an archive".to_owned(),
        ));
    }
    Ok(())
}

fn validate_archive(
    version: &str,
    archive: &ArchiveFile,
    policy: ManifestPolicy,
) -> Result<(), DotnetSdkError> {
    let host = Host(archive.host.clone());
    if !SUPPORTED_HOSTS.contains(&archive.host.as_str()) || archive.format != host.archive_format()
    {
        return Err(DotnetSdkError::Manifest(format!(
            "archive {} has an unsupported host or format",
            archive.host
        )));
    }
    if archive.sha512.len() != 128
        || !archive
            .sha512
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(DotnetSdkError::Manifest(format!(
            "archive {} SHA-512 is not canonical lowercase hexadecimal",
            archive.host
        )));
    }
    match policy {
        ManifestPolicy::Official => {
            let expected = format!(
                "https://builds.dotnet.microsoft.com/dotnet/Sdk/{version}/dotnet-sdk-{version}-{}.{}",
                archive.host,
                archive.format.extension()
            );
            if archive.url != expected {
                return Err(DotnetSdkError::Manifest(format!(
                    "archive {} URL must be {expected}",
                    archive.host
                )));
            }
        }
        #[cfg(any(test, feature = "dotnet-sdk-acceptance"))]
        ManifestPolicy::AcceptanceLoopback => validate_loopback_url(&archive.url)?,
    }
    Ok(())
}

#[cfg(any(test, feature = "dotnet-sdk-acceptance"))]
fn validate_loopback_url(url: &str) -> Result<(), DotnetSdkError> {
    let uri = Uri::from_str(url)
        .map_err(|_| DotnetSdkError::Manifest("acceptance URL is invalid".to_owned()))?;
    let host = uri
        .host()
        .and_then(|value| {
            value
                .strip_prefix('[')
                .and_then(|value| value.strip_suffix(']'))
                .unwrap_or(value)
                .parse::<std::net::IpAddr>()
                .ok()
        })
        .filter(std::net::IpAddr::is_loopback);
    if uri.scheme_str() != Some("http")
        || host.is_none()
        || uri.authority().is_none()
        || uri
            .authority()
            .is_some_and(|authority| authority.as_str().contains('@'))
        || uri.query().is_some()
    {
        return Err(DotnetSdkError::Manifest(
            "acceptance URL must use literal loopback HTTP without a query".to_owned(),
        ));
    }
    Ok(())
}

pub(super) fn encode_lower_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut encoded = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        encoded.push(HEX[(byte >> 4) as usize] as char);
        encoded.push(HEX[(byte & 0x0f) as usize] as char);
    }
    encoded
}

#[cfg(test)]
pub(super) fn load_fixture(bytes: &[u8], host: Host) -> Result<ResolvedManifest, DotnetSdkError> {
    load_bytes(bytes, host, ManifestPolicy::AcceptanceLoopback)
}
