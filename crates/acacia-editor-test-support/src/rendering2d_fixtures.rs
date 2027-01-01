use acacia_core::AssetId;
use acacia_loader::Handle;
use glam::Vec2;

/// Loaded `TextureAtlas` handle. Picking never touches the atlas, but
/// sprites need their `atlas` field resolvable for the render-parity skip
/// check to pass, and tilesets carry one too.
pub fn loaded_atlas_2d() -> Handle<acacia_render2d::TextureAtlas> {
    let atlas = acacia_render2d::engine::texture_atlas_from_data(acacia_render2d::engine::TextureAtlasData {
        width: 256,
        height: 256,
        ..Default::default()
    });
    let h = Handle::<acacia_render2d::TextureAtlas>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&h);
    acacia_loader::engine::handle_set_loaded(&h, atlas);
    h
}

/// Loaded sprite handle: a `size_px` × `size_px` rect at the given `ppu`
/// and `pivot`. Built directly (no importer / import cache), the same way
/// `acacia-render2d`'s render tests do.
pub fn loaded_sprite_2d(size_px: f32, ppu: f32, pivot: Vec2) -> Handle<acacia_render2d::Sprite> {
    let sprite = acacia_render2d::engine::sprite_from_atlas(
        loaded_atlas_2d(),
        acacia_core::engine::rect_between(Vec2::ZERO, Vec2::splat(size_px)),
        pivot,
        ppu,
    );
    let h = Handle::<acacia_render2d::Sprite>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&h);
    acacia_loader::engine::handle_set_loaded(&h, sprite);
    h
}

/// Unloaded sprite handle: never resolves, so picking must skip it.
pub fn unloaded_sprite_2d() -> Handle<acacia_render2d::Sprite> {
    Handle::<acacia_render2d::Sprite>::new(AssetId::new())
}

/// Loaded tileset handle with the given pixel tile size. Tile defs are
/// irrelevant to whole-layer picking, so the list is empty.
#[cfg(feature = "tilemap-fixtures")]
pub fn loaded_tileset_2d(tile_size: glam::UVec2) -> Handle<acacia_tilemap::Tileset2D> {
    let tileset = acacia_tilemap::engine::tilemap2d::new_tileset_2d(loaded_atlas_2d(), tile_size, Vec::new());
    let h = Handle::<acacia_tilemap::Tileset2D>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&h);
    acacia_loader::engine::handle_set_loaded(&h, tileset);
    h
}
