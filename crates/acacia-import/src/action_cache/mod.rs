use std::path::{Path, PathBuf};

use acacia_asset::{ImportActionIdentity, ImportManifest, ImportRecord, ImportResult};

mod http;
mod schema;

pub(crate) use http::HttpActionCacheTransport;

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionCacheStats {
    pub hits: u64,
    pub misses: u64,
    pub stores: u64,
    pub bytes_downloaded: u64,
    pub bytes_uploaded: u64,
    pub fetch_ms: f64,
    pub store_ms: f64,
}

impl ActionCacheStats {
    pub(crate) fn delta_since(&self, baseline: &Self) -> Self {
        Self {
            hits: self.hits.saturating_sub(baseline.hits),
            misses: self.misses.saturating_sub(baseline.misses),
            stores: self.stores.saturating_sub(baseline.stores),
            bytes_downloaded: self.bytes_downloaded.saturating_sub(baseline.bytes_downloaded),
            bytes_uploaded: self.bytes_uploaded.saturating_sub(baseline.bytes_uploaded),
            fetch_ms: (self.fetch_ms - baseline.fetch_ms).max(0.0),
            store_ms: (self.store_ms - baseline.store_ms).max(0.0),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CachedImport {
    pub(crate) record: ImportRecord,
    pub(crate) result: ImportResult,
}

pub(crate) trait ActionCacheTransport: Send + Sync {
    fn fetch(
        &self,
        action: &ImportActionIdentity,
        manifest: &ImportManifest,
        output_dir: &Path,
    ) -> Result<Option<CachedImport>, ActionCacheError>;

    fn store(&self, record: &ImportRecord, output_paths: &[PathBuf]) -> Result<(), ActionCacheError>;

    fn stats(&self) -> ActionCacheStats {
        ActionCacheStats::default()
    }
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum ActionCacheError {
    #[error("action cache endpoint must be an absolute HTTP(S) URL without credentials or query")]
    InvalidEndpoint,
    #[error("authenticated action cache endpoints must use HTTPS")]
    AuthenticatedEndpointRequiresHttps,
    #[error("anonymous HTTP action cache endpoints must use a numeric loopback IP")]
    AnonymousHttpEndpointRequiresLoopback,
    #[error("action cache bearer token is not a canonical HTTP bearer value")]
    InvalidBearerToken,
    #[error("action cache {operation} request failed: {source}")]
    Http {
        operation: &'static str,
        #[source]
        source: ureq::Error,
    },
    #[error("action cache {operation} returned unexpected HTTP status {status}")]
    UnexpectedStatus { operation: &'static str, status: u16 },
    #[error("action cache {operation} returned unexpected Content-Type `{actual}`; expected `{expected}`")]
    UnexpectedContentType {
        operation: &'static str,
        expected: &'static str,
        actual: String,
    },
    #[error("action cache {operation} returned unsupported Content-Encoding `{actual}`")]
    UnexpectedContentEncoding { operation: &'static str, actual: String },
    #[error("action cache descriptor exceeds the {limit_bytes}-byte limit")]
    DescriptorTooLarge { limit_bytes: u64 },
    #[error("action cache descriptor is invalid: {0}")]
    InvalidDescriptor(String),
    #[error("action cache import record is invalid: {0}")]
    InvalidRecord(String),
    #[error("action cache object {sha256} declares {size_bytes} bytes, above the {limit_bytes}-byte limit")]
    ObjectTooLarge {
        sha256: acacia_asset::Sha256Digest,
        size_bytes: u64,
        limit_bytes: u64,
    },
    #[error("action cache object {sha256} size mismatch: expected {expected_bytes} bytes, received {actual_bytes}")]
    ObjectSizeMismatch {
        sha256: acacia_asset::Sha256Digest,
        expected_bytes: u64,
        actual_bytes: u64,
    },
    #[error("action cache object digest mismatch: expected {expected}, received {actual}")]
    ObjectDigestMismatch {
        expected: acacia_asset::Sha256Digest,
        actual: acacia_asset::Sha256Digest,
    },
    #[error("action cache output objects do not exactly match the import record")]
    ObjectSetMismatch,
    #[error("action cache immutable {resource} already exists with different content")]
    ImmutableContentMismatch { resource: &'static str },
    #[error("action cache {operation} I/O failed: {source}")]
    IO {
        operation: &'static str,
        #[source]
        source: std::io::Error,
    },
}

impl ActionCacheError {
    /// Whether the cache answered with content this engine cannot read: a
    /// descriptor, record or object set an older engine may have written
    /// under the same action identity. Transport, limit and integrity
    /// failures are not.
    pub(crate) fn is_stale_content(&self) -> bool {
        matches!(
            self,
            Self::InvalidDescriptor(_) | Self::InvalidRecord(_) | Self::ObjectSetMismatch
        )
    }
}

#[cfg(test)]
#[path = "../tests/action_cache/mod.rs"]
mod tests;
