use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use acacia_core::AssetId;

use crate::catalog::{CatalogEntry, Compression, GroupDescriptor};
use crate::compress::decompress;
use crate::error::AssetError;

const GROUP_MAGIC: [u8; 4] = *b"AGRP";
const GROUP_VERSION: u32 = 1;
const GROUP_FILE_HEADER_LEN: usize = 13;
const GROUP_COMPACT_RECORD_HEADER_LEN: usize = 20;
const GROUP_TABLE_RECORD_LEN: usize = 32;

fn compression_tag(compression: Compression) -> u8 {
    match compression {
        Compression::None => 0,
        Compression::Lz4 => 1,
        Compression::Zstd => 2,
    }
}

fn read_u32_le(data: &[u8], offset: usize, source: &str) -> Result<u32, AssetError> {
    let end = offset.checked_add(4).ok_or_else(|| {
        AssetError::Provider(format!("offset {offset} overflows while reading {source}"))
    })?;
    if end > data.len() {
        return Err(AssetError::Provider(format!(
            "offset {}..{} out of bounds for {} (len {})",
            offset,
            end,
            source,
            data.len()
        )));
    }

    let mut bytes = [0u8; 4];
    bytes.copy_from_slice(&data[offset..end]);
    Ok(u32::from_le_bytes(bytes))
}

fn read_u64_le(data: &[u8], offset: usize, source: &str) -> Result<u64, AssetError> {
    let end = offset.checked_add(8).ok_or_else(|| {
        AssetError::Provider(format!("offset {offset} overflows while reading {source}"))
    })?;
    if end > data.len() {
        return Err(AssetError::Provider(format!(
            "offset {}..{} out of bounds for {} (len {})",
            offset,
            end,
            source,
            data.len()
        )));
    }

    let mut bytes = [0u8; 8];
    bytes.copy_from_slice(&data[offset..end]);
    Ok(u64::from_le_bytes(bytes))
}

fn validate_group_header(
    group: &GroupDescriptor,
    data: &[u8],
    source: &str,
) -> Result<u32, AssetError> {
    if data.len() < GROUP_FILE_HEADER_LEN {
        return Err(AssetError::Provider(format!(
            "group file {} is too short: {} bytes",
            source,
            data.len()
        )));
    }

    if data[0..4] != GROUP_MAGIC {
        return Err(AssetError::Provider(format!(
            "group file {} has invalid magic",
            source
        )));
    }

    let version = read_u32_le(data, 4, source)?;
    if version != GROUP_VERSION {
        return Err(AssetError::Provider(format!(
            "group file {} has unsupported version {}",
            source, version
        )));
    }

    let stored_compression = data[12];
    let expected_compression = compression_tag(group.compression);
    if stored_compression != expected_compression {
        return Err(AssetError::Provider(format!(
            "group file {} compression tag {} does not match catalog tag {}",
            source, stored_compression, expected_compression
        )));
    }

    read_u32_le(data, 8, source)
}

fn extract_compact_group_entry_bytes(
    group: &GroupDescriptor,
    entry: &CatalogEntry,
    data: &[u8],
    source: &str,
) -> Result<Vec<u8>, AssetError> {
    let entry_offset = usize::try_from(entry.offset).map_err(|_| {
        AssetError::Provider(format!(
            "entry offset {} cannot be represented for {}",
            entry.offset, source
        ))
    })?;
    let record_start = GROUP_FILE_HEADER_LEN
        .checked_add(entry_offset)
        .ok_or_else(|| AssetError::Provider(format!("entry offset overflows for {source}")))?;
    let record_header_end = record_start
        .checked_add(GROUP_COMPACT_RECORD_HEADER_LEN)
        .ok_or_else(|| AssetError::Provider(format!("record header overflows for {source}")))?;
    if record_header_end > data.len() {
        return Err(AssetError::Provider(format!(
            "record header {}..{} out of bounds for {} (len {})",
            record_start,
            record_header_end,
            source,
            data.len()
        )));
    }

    let stored_id = &data[record_start..record_start + 16];
    if stored_id != entry.asset_id.uuid().as_bytes() {
        return Err(AssetError::Provider(format!(
            "record at offset {} in {} is for a different asset than {}",
            entry.offset, source, entry.asset_id
        )));
    }

    let stored_compressed_size = read_u32_le(data, record_start + 16, source)?;
    if stored_compressed_size != entry.compressed_size {
        return Err(AssetError::Provider(format!(
            "record for {} in {} has compressed size {}, catalog says {}",
            entry.asset_id, source, stored_compressed_size, entry.compressed_size
        )));
    }

    let payload_start = record_header_end;
    let payload_end = payload_start
        .checked_add(stored_compressed_size as usize)
        .ok_or_else(|| AssetError::Provider(format!("payload range overflows for {source}")))?;
    if payload_end > data.len() {
        return Err(AssetError::Provider(format!(
            "payload {}..{} out of bounds for {} (len {})",
            payload_start,
            payload_end,
            source,
            data.len()
        )));
    }

    let decoded = decompress(&data[payload_start..payload_end], group.compression)?;
    if decoded.len() != entry.uncompressed_size as usize {
        return Err(AssetError::Provider(format!(
            "record for {} in {} decoded to {} bytes, catalog says {}",
            entry.asset_id,
            source,
            decoded.len(),
            entry.uncompressed_size
        )));
    }

    Ok(decoded)
}

fn extract_table_group_entry_bytes(
    group: &GroupDescriptor,
    entry: &CatalogEntry,
    data: &[u8],
    source: &str,
    asset_count: u32,
) -> Result<Vec<u8>, AssetError> {
    let record_count = usize::try_from(asset_count).map_err(|_| {
        AssetError::Provider(format!(
            "asset count {asset_count} cannot be represented for {source}"
        ))
    })?;
    let record_table_size = record_count
        .checked_mul(GROUP_TABLE_RECORD_LEN)
        .ok_or_else(|| AssetError::Provider(format!("record table size overflows for {source}")))?;
    let records_end = GROUP_FILE_HEADER_LEN
        .checked_add(record_table_size)
        .ok_or_else(|| {
            AssetError::Provider(format!("record table range overflows for {source}"))
        })?;
    if records_end > data.len() {
        return Err(AssetError::Provider(format!(
            "record table {}..{} out of bounds for {} (len {})",
            GROUP_FILE_HEADER_LEN,
            records_end,
            source,
            data.len()
        )));
    }

    let mut matching_record_start = None;
    for index in 0..record_count {
        let record_start = GROUP_FILE_HEADER_LEN + index * GROUP_TABLE_RECORD_LEN;
        let stored_id = &data[record_start..record_start + 16];
        if stored_id == entry.asset_id.uuid().as_bytes() {
            matching_record_start = Some(record_start);
            break;
        }
    }

    let record_start = matching_record_start.ok_or_else(|| {
        AssetError::Provider(format!(
            "group file {} has no record for {}",
            source, entry.asset_id
        ))
    })?;
    let stored_offset = read_u64_le(data, record_start + 16, source)?;
    if stored_offset != entry.offset {
        return Err(AssetError::Provider(format!(
            "record for {} in {} has offset {}, catalog says {}",
            entry.asset_id, source, stored_offset, entry.offset
        )));
    }

    let stored_compressed_size = read_u32_le(data, record_start + 24, source)?;
    if stored_compressed_size != entry.compressed_size {
        return Err(AssetError::Provider(format!(
            "record for {} in {} has compressed size {}, catalog says {}",
            entry.asset_id, source, stored_compressed_size, entry.compressed_size
        )));
    }

    let stored_uncompressed_size = read_u32_le(data, record_start + 28, source)?;
    if stored_uncompressed_size != entry.uncompressed_size {
        return Err(AssetError::Provider(format!(
            "record for {} in {} has uncompressed size {}, catalog says {}",
            entry.asset_id, source, stored_uncompressed_size, entry.uncompressed_size
        )));
    }

    let payload_start = usize::try_from(stored_offset).map_err(|_| {
        AssetError::Provider(format!(
            "record for {} in {} has an offset this platform cannot represent",
            entry.asset_id, source
        ))
    })?;
    if payload_start < records_end {
        return Err(AssetError::Provider(format!(
            "record for {} in {} points into the group header or record table",
            entry.asset_id, source
        )));
    }
    let payload_end = payload_start
        .checked_add(stored_compressed_size as usize)
        .ok_or_else(|| AssetError::Provider(format!("payload range overflows for {source}")))?;
    if payload_end > data.len() {
        return Err(AssetError::Provider(format!(
            "payload {}..{} out of bounds for {} (len {})",
            payload_start,
            payload_end,
            source,
            data.len()
        )));
    }

    let decoded = decompress(&data[payload_start..payload_end], group.compression)?;
    if decoded.len() != entry.uncompressed_size as usize {
        return Err(AssetError::Provider(format!(
            "record for {} in {} decoded to {} bytes, catalog says {}",
            entry.asset_id,
            source,
            decoded.len(),
            entry.uncompressed_size
        )));
    }

    Ok(decoded)
}

fn extract_group_entry_bytes(
    group: &GroupDescriptor,
    entry: &CatalogEntry,
    data: &[u8],
    source: &str,
) -> Result<Vec<u8>, AssetError> {
    let asset_count = validate_group_header(group, data, source)?;
    match extract_compact_group_entry_bytes(group, entry, data, source) {
        Ok(decoded) => Ok(decoded),
        Err(compact_error) => {
            match extract_table_group_entry_bytes(group, entry, data, source, asset_count) {
                Ok(decoded) => Ok(decoded),
                Err(_) => Err(compact_error),
            }
        }
    }
}

// ---------------------------------------------------------------------------
// AssetProvider trait
// ---------------------------------------------------------------------------

/// Provides raw bytes for assets. Synchronous in this phase.
pub trait AssetProvider: Send + Sync + 'static {
    /// Whether this provider can serve assets from the given group.
    fn can_serve(&self, group: &GroupDescriptor) -> bool;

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
    fn can_serve(&self, _group: &GroupDescriptor) -> bool {
        true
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
    fn can_serve(&self, group: &GroupDescriptor) -> bool {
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
}

impl LocalProvider {
    pub fn new(root: impl Into<PathBuf>) -> LocalProvider {
        LocalProvider { root: root.into() }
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
    fn can_serve(&self, _group: &GroupDescriptor) -> bool {
        true
    }

    fn fetch(&self, group: &GroupDescriptor, entry: &CatalogEntry) -> Result<Vec<u8>, AssetError> {
        let path = self.group_path(group)?;
        let data = std::fs::read(&path)?;
        extract_group_entry_bytes(group, entry, &data, &path.display().to_string())
    }
}

// ---------------------------------------------------------------------------
// AsyncAssetProvider trait (native only)
// ---------------------------------------------------------------------------

/// Async counterpart to `AssetProvider`. Implementations can perform
/// non-blocking I/O (e.g., network fetches).
#[cfg(not(target_arch = "wasm32"))]
#[allow(async_fn_in_trait)]
pub trait AsyncAssetProvider: Send + Sync + 'static {
    /// Whether this provider can serve assets from the given group.
    fn can_serve(&self, group: &GroupDescriptor) -> bool;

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

#[cfg(all(not(target_arch = "wasm32"), feature = "http"))]
impl AssetProvider for HttpProvider {
    fn can_serve(&self, _group: &GroupDescriptor) -> bool {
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
    fn can_serve(&self, _group: &GroupDescriptor) -> bool {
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
    fn can_serve(&self, _group: &GroupDescriptor) -> bool {
        true
    }

    async fn fetch_async(
        &self,
        group: &GroupDescriptor,
        entry: &CatalogEntry,
    ) -> Result<Vec<u8>, AssetError> {
        let path = self.group_path(group)?;
        let data = tokio::fs::read(&path).await?;
        extract_group_entry_bytes(group, entry, &data, &path.display().to_string())
    }

    async fn fetch_group(&self, group: &GroupDescriptor) -> Result<Vec<u8>, AssetError> {
        let path = self.group_path(group)?;
        let data = tokio::fs::read(&path).await?;
        Ok(data)
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_asset::{GroupCompression, GroupFile, GroupPacker};

    use crate::catalog::{Compression, GroupId};

    fn test_group() -> GroupDescriptor {
        GroupDescriptor {
            id: GroupId(1),
            file: "test.bin".to_string(),
            compression: Compression::None,
            always_loaded: false,
        }
    }

    fn test_entry(id: AssetId) -> CatalogEntry {
        CatalogEntry {
            asset_id: id,
            type_name: "Test".to_string(),
            content_group: GroupId(1),
            offset: 0,
            compressed_size: 4,
            uncompressed_size: 4,
            dependencies: vec![],
            keys: vec![],
            labels: vec![],
        }
    }

    fn unique_temp_dir(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "acacia-loader-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    fn packed_group_for(
        id: AssetId,
        payload: &[u8],
        compression: Compression,
    ) -> (Vec<u8>, GroupDescriptor, CatalogEntry) {
        let compressed = crate::compress::compress(payload, compression).expect("compress");
        let mut group = test_group();
        group.compression = compression;

        let mut body = Vec::new();
        body.extend_from_slice(&GROUP_MAGIC);
        body.extend_from_slice(&GROUP_VERSION.to_le_bytes());
        body.extend_from_slice(&1u32.to_le_bytes());
        body.push(compression_tag(compression));
        body.extend_from_slice(id.uuid().as_bytes());
        body.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
        body.extend_from_slice(&compressed);

        let mut entry = test_entry(id);
        entry.offset = 0;
        entry.compressed_size = compressed.len() as u32;
        entry.uncompressed_size = payload.len() as u32;

        (body, group, entry)
    }

    #[test]
    fn memory_provider_serves_inserted_data() {
        let id = AssetId::new();
        let mut provider = MemoryProvider::new();
        provider.insert(id, b"data".to_vec());

        let group = test_group();
        let entry = test_entry(id);
        let result = provider.fetch(&group, &entry).expect("should fetch");
        assert_eq!(result, b"data");
    }

    #[test]
    fn memory_provider_missing_returns_not_found() {
        let provider = MemoryProvider::new();
        let group = test_group();
        let entry = test_entry(AssetId::new());
        let result = provider.fetch(&group, &entry);
        assert!(result.is_err());
    }

    #[test]
    fn memory_provider_can_serve_any_group() {
        let provider = MemoryProvider::new();
        assert!(provider.can_serve(&test_group()));
    }

    #[test]
    fn local_provider_root() {
        let provider = LocalProvider::new("/tmp/assets");
        assert_eq!(provider.root(), Path::new("/tmp/assets"));
    }

    #[test]
    fn local_provider_fetch_returns_group_payload() {
        let root = unique_temp_dir("local-fetch");
        std::fs::create_dir_all(&root).unwrap();
        let id = AssetId::new();
        let (body, group, entry) = packed_group_for(id, b"payload", Compression::Lz4);
        std::fs::write(root.join("test.bin"), body).unwrap();

        let provider = LocalProvider::new(&root);
        let result = provider.fetch(&group, &entry).expect("should fetch");
        assert_eq!(result, b"payload");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn local_provider_fetches_table_group_payload() {
        let root = unique_temp_dir("local-table-fetch");
        std::fs::create_dir_all(&root).unwrap();
        let id = AssetId::new();
        let payload = b"payload".to_vec();
        let mut packer = GroupPacker::new(GroupCompression::None);
        packer.add(id, payload.clone());
        let body = packer.pack();
        let group_file = GroupFile::from_bytes(&body).expect("parse group");
        let record = group_file
            .records()
            .iter()
            .find(|record| record.asset_id == id)
            .expect("record");
        std::fs::write(root.join("test.bin"), body).unwrap();

        let mut entry = test_entry(id);
        entry.offset = record.offset;
        entry.compressed_size = record.compressed_size;
        entry.uncompressed_size = record.uncompressed_size;
        let provider = LocalProvider::new(&root);
        let result = provider.fetch(&test_group(), &entry).expect("should fetch");
        assert_eq!(result, payload);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn local_provider_async_fetch_returns_group_payload() {
        let root = unique_temp_dir("local-async-fetch");
        std::fs::create_dir_all(&root).unwrap();
        let id = AssetId::new();
        let (body, group, entry) = packed_group_for(id, b"payload", Compression::Lz4);
        std::fs::write(root.join("test.bin"), body).unwrap();

        let provider = LocalProvider::new(&root);
        let result = provider
            .fetch_async(&group, &entry)
            .await
            .expect("should fetch");
        assert_eq!(result, b"payload");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn local_provider_rejects_parent_group_path() {
        let root = unique_temp_dir("local-root");
        std::fs::create_dir_all(&root).unwrap();
        let provider = LocalProvider::new(&root);
        let mut group = test_group();
        group.file = "../outside.bin".to_string();

        let result = provider.fetch(&group, &test_entry(AssetId::new()));
        assert!(matches!(result, Err(AssetError::Provider(_))));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn local_provider_rejects_symlink_escape() {
        #[cfg(unix)]
        {
            let base = std::env::temp_dir().join(format!(
                "acacia-local-provider-symlink-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            let root = base.join("root");
            let outside = base.join("outside");
            std::fs::create_dir_all(&root).unwrap();
            std::fs::create_dir_all(&outside).unwrap();
            std::fs::write(outside.join("asset.bin"), b"data").unwrap();
            std::os::unix::fs::symlink(&outside, root.join("link")).unwrap();

            let provider = LocalProvider::new(&root);
            let mut group = test_group();
            group.file = "link/asset.bin".to_string();

            let result = provider.fetch(&group, &test_entry(AssetId::new()));
            assert!(matches!(result, Err(AssetError::Provider(_))));

            let _ = std::fs::remove_dir_all(&base);
        }
    }

    #[cfg(feature = "http")]
    #[test]
    fn http_provider_async_client_uses_valid_bundled_roots() {
        let _client = build_async_http_client();
    }

    #[cfg(feature = "http")]
    #[test]
    fn http_provider_base_url() {
        let provider = HttpProvider::new("https://cdn.example.com/assets");
        assert_eq!(provider.base_url(), "https://cdn.example.com/assets");
    }

    #[cfg(feature = "http")]
    #[test]
    fn http_provider_strips_trailing_slash() {
        let provider = HttpProvider::new("https://cdn.example.com/assets/");
        assert_eq!(provider.base_url(), "https://cdn.example.com/assets");
    }

    #[cfg(feature = "http")]
    #[test]
    fn http_provider_group_url() {
        let provider = HttpProvider::new("https://cdn.example.com/assets");
        let group = test_group();
        assert_eq!(
            provider.group_url(&group),
            "https://cdn.example.com/assets/test.bin"
        );
    }

    #[cfg(feature = "http")]
    #[test]
    fn http_provider_can_serve_any_group() {
        let provider = HttpProvider::new("https://cdn.example.com");
        assert!(AssetProvider::can_serve(&provider, &test_group()));
    }

    #[cfg(feature = "http")]
    #[test]
    fn http_provider_sync_fetch_returns_correct_slice() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mock_server = rt.block_on(wiremock::MockServer::start());
        let id = AssetId::new();
        let (body, group, entry) = packed_group_for(id, b"payload", Compression::Lz4);
        rt.block_on(async {
            wiremock::Mock::given(wiremock::matchers::method("GET"))
                .and(wiremock::matchers::path("/test.bin"))
                .respond_with(wiremock::ResponseTemplate::new(200).set_body_bytes(body))
                .mount(&mock_server)
                .await;
        });
        let provider = HttpProvider::new(mock_server.uri());
        let result = provider.fetch(&group, &entry).expect("should fetch");
        assert_eq!(result, b"payload");
    }

    #[cfg(feature = "http")]
    #[test]
    fn http_provider_sync_fetch_network_error() {
        let provider = HttpProvider::new("http://127.0.0.1:1");
        let group = test_group();
        let entry = test_entry(AssetId::new());
        let result = provider.fetch(&group, &entry);
        assert!(result.is_err());
    }

    #[cfg(feature = "http")]
    #[tokio::test]
    async fn http_provider_async_fetch_returns_correct_slice() {
        let mock_server = wiremock::MockServer::start().await;
        let id = AssetId::new();
        let (body, group, entry) = packed_group_for(id, b"payload", Compression::Lz4);
        wiremock::Mock::given(wiremock::matchers::method("GET"))
            .and(wiremock::matchers::path("/test.bin"))
            .respond_with(wiremock::ResponseTemplate::new(200).set_body_bytes(body))
            .mount(&mock_server)
            .await;
        let provider = HttpProvider::new(mock_server.uri());
        let result = provider
            .fetch_async(&group, &entry)
            .await
            .expect("should fetch");
        assert_eq!(result, b"payload");
    }

    #[cfg(feature = "http")]
    #[tokio::test]
    async fn http_provider_fetch_group_returns_all_bytes() {
        let mock_server = wiremock::MockServer::start().await;
        let body = b"entiregroupfile";
        wiremock::Mock::given(wiremock::matchers::method("GET"))
            .and(wiremock::matchers::path("/test.bin"))
            .respond_with(wiremock::ResponseTemplate::new(200).set_body_bytes(body.to_vec()))
            .mount(&mock_server)
            .await;
        let provider = HttpProvider::new(mock_server.uri());
        let group = test_group();
        let result = provider.fetch_group(&group).await.expect("should fetch");
        assert_eq!(result, b"entiregroupfile");
    }

    #[cfg(feature = "http")]
    #[tokio::test]
    #[ignore = "requires public HTTPS access"]
    async fn http_provider_https_smoke_accepts_public_roots_and_rejects_self_signed() {
        let mut group = test_group();
        group.file.clear();

        let trusted = HttpProvider::new("https://example.com");
        let body = trusted
            .fetch_group(&group)
            .await
            .expect("Mozilla roots should validate example.com");
        assert!(!body.is_empty());

        let self_signed = HttpProvider::new("https://self-signed.badssl.com");
        assert!(
            self_signed.fetch_group(&group).await.is_err(),
            "a self-signed certificate must remain rejected"
        );
    }

    #[cfg(feature = "http")]
    #[tokio::test]
    async fn http_provider_async_fetch_out_of_bounds() {
        let mock_server = wiremock::MockServer::start().await;
        wiremock::Mock::given(wiremock::matchers::any())
            .respond_with(wiremock::ResponseTemplate::new(200).set_body_bytes(vec![0u8; 4]))
            .mount(&mock_server)
            .await;
        let provider = HttpProvider::new(mock_server.uri());
        let group = test_group();
        let mut entry = test_entry(AssetId::new());
        entry.offset = 0;
        entry.compressed_size = 100;
        let result = provider.fetch_async(&group, &entry).await;
        assert!(result.is_err());
    }
}
