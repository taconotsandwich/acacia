use alloc::sync::Arc;
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use acacia_asset::{AssetGroupCompressionV1, AssetGroupV1};
use acacia_core::AssetId;

use crate::catalog::{CatalogEntry, Compression, GroupDescriptor};
use crate::compress::decompress;
use crate::error::AssetError;

mod group_reads;
use group_reads::GroupReads;

fn group_compression_v1(compression: Compression) -> AssetGroupCompressionV1 {
    match compression {
        Compression::None => AssetGroupCompressionV1::None,
        Compression::Lz4 => AssetGroupCompressionV1::Lz4,
        Compression::Zstd => AssetGroupCompressionV1::Zstd,
    }
}

fn extract_group_entry_bytes(
    group: &GroupDescriptor,
    entry: &CatalogEntry,
    data: &[u8],
    source: &str,
) -> Result<Vec<u8>, AssetError> {
    let asset_group = AssetGroupV1::from_bytes(data).map_err(|error| {
        AssetError::Provider(format!("invalid asset group V1 {source}: {error}"))
    })?;
    let expected_compression = group_compression_v1(group.compression);
    if asset_group.compression() != expected_compression {
        return Err(AssetError::Provider(format!(
            "asset group V1 {source} uses {:?} compression, catalog requires {:?}",
            asset_group.compression(),
            expected_compression
        )));
    }

    let record = asset_group.record(entry.asset_id).ok_or_else(|| {
        AssetError::Provider(format!(
            "asset group V1 {source} has no record for {}",
            entry.asset_id
        ))
    })?;
    if record.offset != entry.offset {
        return Err(AssetError::Provider(format!(
            "record for {} in {source} has offset {}, catalog says {}",
            entry.asset_id, record.offset, entry.offset
        )));
    }
    if record.compressed_size != entry.compressed_size {
        return Err(AssetError::Provider(format!(
            "record for {} in {source} has compressed size {}, catalog says {}",
            entry.asset_id, record.compressed_size, entry.compressed_size
        )));
    }

    let encoded = asset_group.encoded_asset(entry.asset_id).ok_or_else(|| {
        AssetError::Provider(format!(
            "asset group V1 {source} payload for {} is unavailable",
            entry.asset_id
        ))
    })?;
    let decoded = decompress(encoded, group.compression)?;
    if decoded.len() != entry.uncompressed_size as usize {
        return Err(AssetError::Provider(format!(
            "record for {} in {source} decoded to {} bytes, catalog says {}",
            entry.asset_id,
            decoded.len(),
            entry.uncompressed_size
        )));
    }
    Ok(decoded)
}

// ---------------------------------------------------------------------------
// AssetProvider trait
// ---------------------------------------------------------------------------

/// Provides raw bytes for assets. Synchronous in this phase.
pub trait AssetProvider: Send + Sync + 'static {
    /// Whether this provider holds the asset `entry` names, in the `group`
    /// the catalog places it in. The server fetches from the first provider
    /// that holds it, so a provider that claims what it does not hold hides
    /// the providers after it that do.
    fn can_serve(&self, group: &GroupDescriptor, entry: &CatalogEntry) -> bool;

    /// Fetch raw bytes for a single asset entry.
    fn fetch(&self, group: &GroupDescriptor, entry: &CatalogEntry) -> Result<Vec<u8>, AssetError>;
}

// ---------------------------------------------------------------------------
// MemoryProvider
// ---------------------------------------------------------------------------

/// In-memory provider for testing. Assets are pre-loaded as byte vectors.
pub struct MemoryProvider {
    data: HashMap<AssetId, Vec<u8>>,
}

impl MemoryProvider {
    pub fn new() -> MemoryProvider {
        MemoryProvider {
            data: HashMap::new(),
        }
    }

    pub fn insert(&mut self, id: AssetId, bytes: Vec<u8>) {
        self.data.insert(id, bytes);
    }
}

impl Default for MemoryProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl AssetProvider for MemoryProvider {
    fn can_serve(&self, _group: &GroupDescriptor, entry: &CatalogEntry) -> bool {
        self.data.contains_key(&entry.asset_id)
    }

    fn fetch(&self, _group: &GroupDescriptor, entry: &CatalogEntry) -> Result<Vec<u8>, AssetError> {
        self.data
            .get(&entry.asset_id)
            .cloned()
            .ok_or_else(|| AssetError::NotFound(format!("asset {} not in memory", entry.asset_id)))
    }
}

// ---------------------------------------------------------------------------
// PackedMemoryProvider
// ---------------------------------------------------------------------------

/// In-memory provider for packed content-group files.
///
/// Browser runtimes fetch each group file before app startup, then serve
/// catalog entries by extracting bytes from the stored group payload.
pub struct PackedMemoryProvider {
    groups: HashMap<String, Vec<u8>>,
}

impl PackedMemoryProvider {
    pub fn new() -> Self {
        Self {
            groups: HashMap::new(),
        }
    }

    pub fn insert_group(&mut self, file: impl Into<String>, bytes: Vec<u8>) {
        self.groups.insert(file.into(), bytes);
    }

    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }
}

impl Default for PackedMemoryProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl AssetProvider for PackedMemoryProvider {
    fn can_serve(&self, group: &GroupDescriptor, _entry: &CatalogEntry) -> bool {
        self.groups.contains_key(&group.file)
    }

    fn fetch(&self, group: &GroupDescriptor, entry: &CatalogEntry) -> Result<Vec<u8>, AssetError> {
        let data = self.groups.get(&group.file).ok_or_else(|| {
            AssetError::NotFound(format!("packed group {} not in memory", group.file))
        })?;
        extract_group_entry_bytes(group, entry, data, &group.file)
    }
}

// ---------------------------------------------------------------------------
// LocalProvider
// ---------------------------------------------------------------------------

/// Reads asset data from the local filesystem relative to a root directory.
pub struct LocalProvider {
    root: PathBuf,
    reads: Arc<GroupReads>,
}

impl LocalProvider {
    pub fn new(root: impl Into<PathBuf>) -> LocalProvider {
        LocalProvider {
            root: root.into(),
            reads: Arc::new(GroupReads::default()),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn group_path(&self, group: &GroupDescriptor) -> Result<PathBuf, AssetError> {
        let group_file = Path::new(&group.file);
        if group_file.is_absolute()
            || group_file.components().any(|component| {
                matches!(
                    component,
                    Component::ParentDir | Component::RootDir | Component::Prefix(_)
                )
            })
        {
            return Err(AssetError::Provider(format!(
                "group path {} escapes provider root {}",
                group.file,
                self.root.display()
            )));
        }

        let root = std::fs::canonicalize(&self.root)?;
        let path = std::fs::canonicalize(root.join(group_file))?;
        if !path.starts_with(&root) {
            return Err(AssetError::Provider(format!(
                "group path {} escapes provider root {}",
                group.file,
                root.display()
            )));
        }
        Ok(path)
    }
}

impl AssetProvider for LocalProvider {
    /// A group file under the root holds what the catalog places in it.
    fn can_serve(&self, group: &GroupDescriptor, _entry: &CatalogEntry) -> bool {
        self.group_path(group).is_ok()
    }

    fn fetch(&self, group: &GroupDescriptor, entry: &CatalogEntry) -> Result<Vec<u8>, AssetError> {
        let path = self.group_path(group)?;
        fetch_local_entry(&self.reads, &path, group, entry)
    }
}

fn fetch_local_entry(
    reads: &GroupReads,
    path: &Path,
    group: &GroupDescriptor,
    entry: &CatalogEntry,
) -> Result<Vec<u8>, AssetError> {
    reads.with_bytes(
        path,
        || std::fs::read(path),
        |data| extract_group_entry_bytes(group, entry, data, &path.display().to_string()),
    )
}

// ---------------------------------------------------------------------------
// AsyncAssetProvider trait (native only)
// ---------------------------------------------------------------------------

/// Async counterpart to `AssetProvider`. Implementations can perform
/// non-blocking I/O (e.g., network fetches).
#[cfg(not(target_arch = "wasm32"))]
#[allow(async_fn_in_trait)]
pub trait AsyncAssetProvider: Send + Sync + 'static {
    /// Whether this provider holds the asset `entry` names, in the `group`
    /// the catalog places it in, as [`AssetProvider::can_serve`] answers.
    fn can_serve(&self, group: &GroupDescriptor, entry: &CatalogEntry) -> bool;

    /// Fetch raw bytes for a single asset entry asynchronously.
    async fn fetch_async(
        &self,
        group: &GroupDescriptor,
        entry: &CatalogEntry,
    ) -> Result<Vec<u8>, AssetError>;

    /// Fetch an entire content group's raw data at once. This is more
    /// efficient than individual fetches for network providers.
    async fn fetch_group(&self, group: &GroupDescriptor) -> Result<Vec<u8>, AssetError>;
}

// ---------------------------------------------------------------------------
// HttpProvider (native http feature only)
// ---------------------------------------------------------------------------

/// Fetches assets from a remote HTTP(S) server.
///
/// The provider resolves group files relative to a base URL:
/// `{base_url}/{group.file}`.
///
/// Stores a `reqwest::Client` (async) and `ureq::Agent` (sync) for connection
/// pooling across requests.
#[cfg(all(not(target_arch = "wasm32"), feature = "http"))]
pub struct HttpProvider {
    base_url: String,
    async_client: reqwest::Client,
    sync_agent: ureq::Agent,
}

#[cfg(all(not(target_arch = "wasm32"), feature = "http"))]
fn build_async_http_client() -> reqwest::Client {
    let roots = webpki_root_certs::TLS_SERVER_ROOT_CERTS.iter().map(|cert| {
        reqwest::Certificate::from_der(cert.as_ref())
            .expect("bundled Mozilla root certificate must be valid DER")
    });
    reqwest::Client::builder()
        .tls_certs_only(roots)
        .build()
        .expect("failed to build reqwest client with bundled Mozilla roots")
}

#[cfg(all(not(target_arch = "wasm32"), feature = "http"))]
impl HttpProvider {
    /// Create a new HttpProvider with the given base URL.
    ///
    /// The base URL should not include a trailing slash.
    pub fn new(base_url: impl Into<String>) -> Self {
        let mut url = base_url.into();
        if url.ends_with('/') {
            url.pop();
        }
        Self {
            base_url: url,
            async_client: build_async_http_client(),
            sync_agent: ureq::Agent::new_with_defaults(),
        }
    }

    /// Get the base URL.
    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// Build the full URL for a group file.
    pub fn group_url(&self, group: &GroupDescriptor) -> String {
        format!("{}/{}", self.base_url, group.file)
    }
}

/// A server says what it holds only when it is asked for it, so an HTTP
/// provider claims every asset and belongs after the providers that can tell.
#[cfg(all(not(target_arch = "wasm32"), feature = "http"))]
impl AssetProvider for HttpProvider {
    fn can_serve(&self, _group: &GroupDescriptor, _entry: &CatalogEntry) -> bool {
        true
    }

    fn fetch(&self, group: &GroupDescriptor, entry: &CatalogEntry) -> Result<Vec<u8>, AssetError> {
        let url = self.group_url(group);
        let response = self
            .sync_agent
            .get(&url)
            .call()
            .map_err(|e| AssetError::Provider(format!("HTTP GET {url} failed: {e}")))?;
        let data = response.into_body().read_to_vec().map_err(|e| {
            AssetError::Provider(format!("failed to read response body from {url}: {e}"))
        })?;
        extract_group_entry_bytes(group, entry, &data, &url)
    }
}

#[cfg(all(not(target_arch = "wasm32"), feature = "http"))]
impl AsyncAssetProvider for HttpProvider {
    fn can_serve(&self, _group: &GroupDescriptor, _entry: &CatalogEntry) -> bool {
        true
    }

    async fn fetch_async(
        &self,
        group: &GroupDescriptor,
        entry: &CatalogEntry,
    ) -> Result<Vec<u8>, AssetError> {
        let url = self.group_url(group);
        let data = self
            .async_client
            .get(&url)
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(|e| AssetError::Provider(format!("HTTP GET {url} failed: {e}")))?
            .bytes()
            .await
            .map_err(|e| {
                AssetError::Provider(format!("failed to read response body from {url}: {e}"))
            })?;
        extract_group_entry_bytes(group, entry, &data, &url)
    }

    async fn fetch_group(&self, group: &GroupDescriptor) -> Result<Vec<u8>, AssetError> {
        let url = self.group_url(group);
        let data = self
            .async_client
            .get(&url)
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(|e| AssetError::Provider(format!("HTTP GET {url} failed: {e}")))?
            .bytes()
            .await
            .map_err(|e| {
                AssetError::Provider(format!("failed to read response body from {url}: {e}"))
            })?;
        Ok(data.to_vec())
    }
}

/// Async wrapper around `LocalProvider` for consistency.
#[cfg(not(target_arch = "wasm32"))]
impl AsyncAssetProvider for LocalProvider {
    fn can_serve(&self, group: &GroupDescriptor, entry: &CatalogEntry) -> bool {
        AssetProvider::can_serve(self, group, entry)
    }

    async fn fetch_async(
        &self,
        group: &GroupDescriptor,
        entry: &CatalogEntry,
    ) -> Result<Vec<u8>, AssetError> {
        let path = self.group_path(group)?;
        #[cfg(feature = "async-loading")]
        {
            let reads = Arc::clone(&self.reads);
            let group = group.clone();
            let entry = entry.clone();
            tokio::task::spawn_blocking(move || fetch_local_entry(&reads, &path, &group, &entry))
                .await
                .map_err(|error| AssetError::Provider(format!("group read task failed: {error}")))?
        }
        #[cfg(not(feature = "async-loading"))]
        fetch_local_entry(&self.reads, &path, group, entry)
    }

    async fn fetch_group(&self, group: &GroupDescriptor) -> Result<Vec<u8>, AssetError> {
        let path = self.group_path(group)?;
        #[cfg(feature = "async-loading")]
        let data = tokio::fs::read(&path).await?;
        #[cfg(not(feature = "async-loading"))]
        let data = std::fs::read(&path)?;
        Ok(data)
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/provider/mod.rs"]
mod tests;
