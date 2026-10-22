use super::*;
use acacia_asset::encode_asset_group_v1;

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
    let encoded = encode_asset_group_v1(
        group_compression_v1(compression),
        &[(id, compressed.as_slice())],
    )
    .expect("encode group");
    let record = &encoded.records()[0];

    let mut entry = test_entry(id);
    entry.offset = record.offset;
    entry.compressed_size = record.compressed_size;
    entry.uncompressed_size = payload.len() as u32;

    (encoded.into_bytes(), group, entry)
}

#[cfg(all(not(target_arch = "wasm32"), not(feature = "async-loading")))]
fn ready_future_output<F: core::future::Future>(future: F) -> F::Output {
    struct NoopWake;

    impl alloc::task::Wake for NoopWake {
        fn wake(self: alloc::sync::Arc<Self>) {}
    }

    let waker = core::task::Waker::from(alloc::sync::Arc::new(NoopWake));
    let mut context = core::task::Context::from_waker(&waker);
    let mut future = core::pin::pin!(future);
    match core::future::Future::poll(future.as_mut(), &mut context) {
        core::task::Poll::Ready(output) => output,
        core::task::Poll::Pending => panic!("synchronous provider future returned pending"),
    }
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
fn memory_provider_claims_only_the_assets_inserted_into_it() {
    let held = AssetId::new();
    let mut provider = MemoryProvider::new();
    provider.insert(held, b"data".to_vec());
    assert!(provider.can_serve(&test_group(), &test_entry(held)));
    assert!(!provider.can_serve(&test_group(), &test_entry(AssetId::new())));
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
    let (body, group, entry) = packed_group_for(id, b"payload", Compression::None);
    std::fs::write(root.join("test.bin"), body).unwrap();

    let provider = LocalProvider::new(&root);
    let result = provider.fetch(&group, &entry).expect("should fetch");
    assert_eq!(result, b"payload");

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn local_provider_claims_only_the_group_files_under_its_root() {
    let root = unique_temp_dir("local-claims");
    std::fs::create_dir_all(&root).unwrap();
    let id = AssetId::new();
    let (body, group, entry) = packed_group_for(id, b"payload", Compression::None);
    let provider = LocalProvider::new(&root);
    assert!(
        !AssetProvider::can_serve(&provider, &group, &entry),
        "the provider claimed a group file its root does not hold"
    );
    std::fs::write(root.join("test.bin"), body).unwrap();
    assert!(AssetProvider::can_serve(&provider, &group, &entry));

    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(all(not(target_arch = "wasm32"), feature = "async-loading"))]
#[tokio::test]
async fn local_provider_async_fetch_returns_group_payload() {
    let root = unique_temp_dir("local-async-fetch");
    std::fs::create_dir_all(&root).unwrap();
    let id = AssetId::new();
    let (body, group, entry) = packed_group_for(id, b"payload", Compression::None);
    std::fs::write(root.join("test.bin"), body).unwrap();

    let provider = LocalProvider::new(&root);
    let result = provider
        .fetch_async(&group, &entry)
        .await
        .expect("should fetch");
    assert_eq!(result, b"payload");

    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(all(not(target_arch = "wasm32"), not(feature = "async-loading")))]
#[test]
fn local_provider_async_methods_use_sync_io_without_runtime() {
    let root = unique_temp_dir("local-sync-async-fetch");
    std::fs::create_dir_all(&root).unwrap();
    let id = AssetId::new();
    let (body, group, entry) = packed_group_for(id, b"payload", Compression::None);
    std::fs::write(root.join("test.bin"), &body).unwrap();

    let provider = LocalProvider::new(&root);
    let result = ready_future_output(provider.fetch_async(&group, &entry)).expect("should fetch");
    assert_eq!(result, b"payload");
    let group_data = ready_future_output(provider.fetch_group(&group)).expect("should fetch group");
    assert_eq!(group_data, body);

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
    assert!(AssetProvider::can_serve(
        &provider,
        &test_group(),
        &test_entry(AssetId::new())
    ));
}

#[cfg(all(feature = "http", feature = "async-loading"))]
#[test]
fn http_provider_sync_fetch_returns_correct_slice() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let mock_server = rt.block_on(wiremock::MockServer::start());
    let id = AssetId::new();
    let (body, group, entry) = packed_group_for(id, b"payload", Compression::None);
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

#[cfg(all(feature = "http", feature = "async-loading"))]
#[tokio::test]
async fn http_provider_async_fetch_returns_correct_slice() {
    let mock_server = wiremock::MockServer::start().await;
    let id = AssetId::new();
    let (body, group, entry) = packed_group_for(id, b"payload", Compression::None);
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

#[cfg(all(feature = "http", feature = "async-loading"))]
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

#[cfg(all(feature = "http", feature = "async-loading"))]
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

#[cfg(all(feature = "http", feature = "async-loading"))]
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
