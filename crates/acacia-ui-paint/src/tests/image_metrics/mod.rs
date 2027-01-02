use super::*;
use acacia_core::engine::EntityBits;
#[test]
fn frame_replacement_releases_missing_sources_and_tracks_new_dimensions() {
    let id = UIDynamicSourceId::new(
        acacia_core::engine::window_id_from_raw(1),
        acacia_core::Entity::new(10, 1),
    );
    let dynamic = UIImageSource::Dynamic(id);
    let asset = UIImageSource::Key("atlas/icon".into());
    let resolved = |size_px| ResolvedUIImage {
        uv_min: [0.25; 2],
        uv_max: [0.5; 2],
        size_px,
    };
    let mut images = HashMap::from([
        (asset.clone(), resolved([24., 12.])),
        (dynamic.clone(), resolved([1920., 1080.])),
    ]);
    let mut metrics = UIImageMetrics::default();
    metrics.replace_resolved(&images);
    assert_eq!(metrics.asset_size("atlas/icon"), Some([24., 12.]));
    assert_eq!(metrics.source_size(&dynamic), Some([1920., 1080.]));
    images.remove(&asset);
    images.insert(dynamic.clone(), resolved([640., 480.]));
    metrics.replace_resolved(&images);
    assert_eq!(metrics.asset_size("atlas/icon"), None);
    assert_eq!(metrics.source_size(&dynamic), Some([640., 480.]));
    images.insert(dynamic.clone(), resolved([f32::NAN, 480.]));
    metrics.replace_resolved(&images);
    assert_eq!(metrics.source_size(&dynamic), None);
    images.insert(asset, resolved([20., 20.]));
    metrics.replace_resolved(&images);
    metrics.clear();
    assert_eq!(metrics.asset_size("atlas/icon"), None);
}

#[test]
fn an_image_named_by_id_keeps_its_own_size_apart_from_keys() {
    let id = acacia_core::AssetId::new();
    let by_id = UIImageSource::Id(id);
    let by_key = UIImageSource::Key(format!("asset:{id}"));
    let resolved = |size_px| ResolvedUIImage {
        uv_min: [0.0; 2],
        uv_max: [1.0; 2],
        size_px,
    };
    let mut metrics = UIImageMetrics::default();
    metrics.replace_resolved(&HashMap::from([(by_id.clone(), resolved([32., 16.]))]));
    assert_eq!(metrics.source_size(&by_id), Some([32., 16.]));
    assert_eq!(metrics.resolve_id_size(None, id), Some([32., 16.]));
    assert_eq!(metrics.source_size(&by_key), None);
    assert_eq!(metrics.resolve_id_size(None, acacia_core::AssetId::new()), None);

    metrics.replace_resolved(&HashMap::from([(by_id.clone(), resolved([0., 16.]))]));
    assert_eq!(metrics.source_size(&by_id), None);
    metrics.replace_resolved(&HashMap::from([(by_id.clone(), resolved([8., 8.]))]));
    metrics.clear();
    assert_eq!(metrics.resolve_id_size(None, id), None);
}

#[test]
fn an_id_resolves_its_size_from_a_texture_the_server_holds() {
    let id = acacia_core::AssetId::new();
    let mut server = AssetServer::new();
    server.register_loader(acacia_image::ImageLoader);
    let metrics = UIImageMetrics::default();
    assert_eq!(metrics.resolve_id_size(Some(&server), id), None);

    let mut image = b"ATEX".to_vec();
    for value in [
        acacia_image::ATEX_VERSION,
        3,
        2,
        acacia_image::ImageFormat::Rgba8.stable_id(),
        1,
        24,
    ] {
        image.extend_from_slice(&value.to_le_bytes());
    }
    image.extend_from_slice(&[255; 24]);
    let texture = server.load_from_bytes::<acacia_image::Texture>(id, &image);
    assert!(texture.get().is_some());
    assert_eq!(metrics.resolve_id_size(Some(&server), id), Some([3., 2.]));
    assert_eq!(
        metrics.resolve_asset_size(Some(&server), &format!("asset:{id}")),
        Some([3., 2.])
    );
}
