use super::*;
#[test]
fn frame_replacement_releases_missing_sources_and_tracks_new_dimensions() {
    let id = UIDynamicSourceId::new(acacia_window::WindowId(1), acacia_ui_api::UIElementId::new(10, 1));
    let dynamic = UIImageSource::Dynamic(id);
    let asset = UIImageSource::Asset("atlas/icon".into());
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
