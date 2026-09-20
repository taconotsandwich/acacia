use super::*;

#[test]
fn asset_row_carries_kind_icon_and_thumbnail_flag() {
    let thumbs = crate::thumbnails::create_thumbnail_cache();
    // A non-image asset: no real preview, so the row shows its kind glyph.
    let data = AssetEntry::new(
        "d1",
        "Goblin",
        "acacia.asset.data",
        "data/goblin.acaciadata",
    );
    let data_row = asset_row(&data, "", &thumbs, "/unused");
    assert_eq!(data_row.icon.as_str(), "circle-stack");
    assert!(!data_row.has_thumbnail);

    // An image asset: a decoded preview exists, so the row keeps the thumbnail
    // and the per-kind glyph is suppressed by `has_thumbnail`.
    let texture = AssetEntry::new("t1", "Hero", "acacia.image.texture", "art/hero.png");
    let texture_row = asset_row(&texture, "", &thumbs, "/unused");
    assert_eq!(texture_row.icon.as_str(), "photo");
    assert!(texture_row.has_thumbnail);

    // A video clip: a decoded poster frame exists, so the tile must show it
    // rather than fall back to the kind glyph. (Regression guard: the flag
    // must track `is_video_asset`, not just `is_image_path`.)
    let clip = AssetEntry::new("v1", "Intro", "acacia.video.videoclip", "videos/intro.avi");
    let clip_row = asset_row(&clip, "", &thumbs, "/unused");
    assert!(
        clip_row.has_thumbnail,
        "a VideoClip row must advertise its poster thumbnail"
    );
}
