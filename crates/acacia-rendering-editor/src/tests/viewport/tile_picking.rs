use super::*;

/// Spawn a position-only tilemap node and return its entity. The tilemap
/// starts all-empty (`Tilemap::empty`) with `size` cell bounds whose min
/// cell is `(0, 0)`; seed occupied cells with [`Tilemap::set_tile`] via
/// `world.get_component_mut` as the test needs.
pub fn spawn_tilemap_node(
    r: &mut ViewportRenderer,
    id: &str,
    origin: Vec2,
    size: glam::UVec2,
    sort_layer: u8,
    sort_order: i16,
    projection: acacia_tilemap::Projection,
) -> Entity {
    let entity = r.app.world.spawn();
    r.app.world.add_component(
        entity,
        GlobalTransform2D {
            position: origin,
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );
    let tilemap = acacia_tilemap::Tilemap2D::empty(
        loaded_tileset_2d(glam::UVec2::splat(16)),
        Handle::<acacia_tilemap::TileData>::new(AssetId::new()),
        acacia_tilemap::RectInt::new(glam::IVec2::ZERO, size.as_ivec2()),
        sort_layer,
        sort_order,
    )
    .with_projection(projection);
    r.app.world.add_component(entity, tilemap);
    r.entity_to_node.insert(entity, id.to_string());
    entity
}

/// Mark tile `(x, y)` occupied (tile id `0`) on the tilemap component of
/// `entity`.
pub fn occupy_tile(r: &mut ViewportRenderer, entity: Entity, x: i32, y: i32) {
    let tilemap = r
        .app
        .world
        .get_component_mut::<acacia_tilemap::Tilemap2D>(entity)
        .expect("entity has a Tilemap component");
    tilemap
        .set_tile(glam::IVec2::new(x, y), acacia_tilemap::TileCell::new(0))
        .expect("the cell bounds grow to hold the tile");
}

/// World-space centre of isometric cell `(gx, gy)` for a map whose
/// `(0, 0)` tile centre sits at `origin`, using the live test ppu and the
/// given pixel tile size. Mirrors the shader's iso placement
/// `origin + ((gx − gy)·tw/2, −(gx + gy)·th/2)` so the editor iso tests can
/// aim clicks at exact cell centres / edges.
pub fn iso_cell_center(r: &ViewportRenderer, origin: Vec2, tile_px: u32, gx: i32, gy: i32) -> Vec2 {
    let ppu = r
        .app
        .world
        .get_resource::<acacia_render2d::PixelsPerUnit>()
        .map(|ppu| *ppu)
        .unwrap_or_default()
        .0;
    let t = tile_px as f32 / ppu;
    origin
        + acacia_tilemap::Projection::Isometric
            .cell_centre_local(glam::IVec2::new(gx, gy), Vec2::splat(t))
}
