use super::*;

/// Spawn a position-only tilemap node and return its entity. The tilemap
/// starts all-empty (`Tilemap::empty`) with `size` cell bounds whose min
/// cell is `(0, 0)`; seed occupied cells with [`Tilemap::set_tile`] via
/// `world.get_component_mut` as the test needs.
fn spawn_tilemap_node(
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
fn occupy_tile(r: &mut ViewportRenderer, entity: Entity, x: i32, y: i32) {
    let tilemap = r
        .app
        .world
        .get_component_mut::<acacia_tilemap::Tilemap2D>(entity)
        .expect("entity has a Tilemap component");
    tilemap
        .set_tile(glam::IVec2::new(x, y), acacia_tilemap::TileCell::new(0))
        .expect("the cell bounds grow to hold the tile");
}

#[test]
fn pick_2d_tilemap_occupied_cell_returns_node() {
    // 4x4 grid of 16px tiles, ppu 100 -> 0.16 world units per tile -> the
    // map spans [0, 0.64] in both axes from its origin at (-0.32, -0.32),
    // i.e. centered on the origin. The centre pixel maps to world (0, 0),
    // which is cell (2, 2) in local space [0.32, 0.32].
    let mut r = ViewportRenderer::new(256, 256);
    let entity = spawn_tilemap_node(
        &mut r,
        "map",
        Vec2::splat(-0.32),
        glam::UVec2::splat(4),
        0,
        0,
        acacia_tilemap::Projection::Orthogonal,
    );
    occupy_tile(&mut r, entity, 2, 2);
    r.configure_editor_camera_2d();

    // Centre pixel -> world origin -> occupied cell (2, 2) -> hit.
    assert_eq!(r.pick_node_at(128.0, 128.0).as_deref(), Some("map"));
    // A pixel mapping far outside the small map -> miss.
    let outside = world_to_pixel(&r, Vec2::new(2.0, 2.0));
    assert_eq!(r.pick_node_at(outside.x, outside.y), None);
}

#[test]
fn pick_2d_tilemap_empty_cell_inside_aabb_misses() {
    // Occupied cell (0, 0) only. The centre pixel maps to cell (2, 2),
    // which is empty though well inside the layer AABB -> miss.
    let mut r = ViewportRenderer::new(256, 256);
    let entity = spawn_tilemap_node(
        &mut r,
        "map",
        Vec2::splat(-0.32),
        glam::UVec2::splat(4),
        0,
        0,
        acacia_tilemap::Projection::Orthogonal,
    );
    occupy_tile(&mut r, entity, 0, 0);
    r.configure_editor_camera_2d();

    // Centre pixel (cell 2,2) is empty -> miss, even though it is inside
    // the AABB that the old whole-layer test would have hit.
    assert_eq!(r.pick_node_at(128.0, 128.0), None);
    // The occupied corner cell (0, 0) spans world [-0.32, -0.16] -> centre
    // (-0.24, -0.24) -> hit.
    let on_cell = world_to_pixel(&r, Vec2::splat(-0.24));
    assert_eq!(r.pick_node_at(on_cell.x, on_cell.y).as_deref(), Some("map"));
}

#[test]
fn pick_2d_tilemap_far_edge_cells_hit() {
    // Occupy the last row/column cell (3, 3): its world AABB is
    // [0.16, 0.32] in both axes. Its centre (0.24, 0.24) must hit, while
    // a point just past the map's far edge (0.33, 0.33) must miss.
    let mut r = ViewportRenderer::new(256, 256);
    let entity = spawn_tilemap_node(
        &mut r,
        "map",
        Vec2::splat(-0.32),
        glam::UVec2::splat(4),
        0,
        0,
        acacia_tilemap::Projection::Orthogonal,
    );
    occupy_tile(&mut r, entity, 3, 3);
    r.configure_editor_camera_2d();

    let on_cell = world_to_pixel(&r, Vec2::splat(0.24));
    assert_eq!(
        r.pick_node_at(on_cell.x, on_cell.y).as_deref(),
        Some("map"),
        "far-corner cell (3,3) is occupied -> hit"
    );
    // Just past the far edge of the map (extent ends at +0.32 world).
    let past_edge = world_to_pixel(&r, Vec2::splat(0.4));
    assert_eq!(r.pick_node_at(past_edge.x, past_edge.y), None);
}

#[test]
fn pick_2d_tilemap_below_left_of_origin_misses() {
    // Exercise the negative-local guard: a point left/below the origin
    // must never wrap into a valid cell. Occupy everything so only the
    // guard (not emptiness) can produce the miss.
    let mut r = ViewportRenderer::new(256, 256);
    let entity = spawn_tilemap_node(
        &mut r,
        "map",
        Vec2::ZERO,
        glam::UVec2::splat(4),
        0,
        0,
        acacia_tilemap::Projection::Orthogonal,
    );
    for y in 0..4 {
        for x in 0..4 {
            occupy_tile(&mut r, entity, x, y);
        }
    }
    r.configure_editor_camera_2d();

    // Origin is (0, 0); cell (0, 0) spans world [0, 0.16]. A point at
    // (-0.05, -0.05) is below-left of the origin -> miss (guard), not a
    // wrapped-u32 cell.
    let below_left = world_to_pixel(&r, Vec2::splat(-0.05));
    assert_eq!(r.pick_node_at(below_left.x, below_left.y), None);
    // Sanity: the in-bounds occupied origin cell still hits.
    let inside = world_to_pixel(&r, Vec2::splat(0.08));
    assert_eq!(r.pick_node_at(inside.x, inside.y).as_deref(), Some("map"));
}

#[test]
fn pick_2d_tilemap_hits_a_tile_written_below_cell_zero() {
    // Writing cell (-1, -1) grows the bounds below cell (0, 0), so the
    // point below-left of the origin that the guard above rejects now lands
    // on that occupied cell, while cell (-2, -2) stays outside the bounds.
    let mut r = ViewportRenderer::new(256, 256);
    let entity = spawn_tilemap_node(
        &mut r,
        "map",
        Vec2::ZERO,
        glam::UVec2::splat(4),
        0,
        0,
        acacia_tilemap::Projection::Orthogonal,
    );
    occupy_tile(&mut r, entity, -1, -1);
    r.configure_editor_camera_2d();

    // Cell (-1, -1) spans world [-0.16, 0] -> centre (-0.08, -0.08) -> hit.
    let grown = world_to_pixel(&r, Vec2::splat(-0.08));
    assert_eq!(r.pick_node_at(grown.x, grown.y).as_deref(), Some("map"));
    let beyond = world_to_pixel(&r, Vec2::splat(-0.24));
    assert_eq!(r.pick_node_at(beyond.x, beyond.y), None);
}

#[test]
fn pick_2d_tilemap_unhydrated_all_none_never_hits() {
    // An unhydrated map (all-None tiles, as `Tilemap::empty` produces)
    // must not steal picks anywhere inside its AABB.
    let mut r = ViewportRenderer::new(256, 256);
    spawn_tilemap_node(
        &mut r,
        "map",
        Vec2::splat(-0.32),
        glam::UVec2::splat(4),
        0,
        0,
        acacia_tilemap::Projection::Orthogonal,
    );
    r.configure_editor_camera_2d();

    // Centre of the AABB -> miss because every cell is empty.
    assert_eq!(r.pick_node_at(128.0, 128.0), None);
}

#[test]
fn pick_2d_higher_layer_empty_cell_falls_through_to_lower() {
    // The dogfood scenario: a top-layer tilemap whose clicked cell is empty
    // must fall through to a lower tilemap whose cell at that spot is
    // occupied. Both maps are centred on the origin; the centre pixel lands
    // on cell (2, 2) of each.
    let mut r = ViewportRenderer::new(256, 256);

    // Lower map on layer 0 with cell (2, 2) occupied.
    let lower = spawn_tilemap_node(
        &mut r,
        "lower",
        Vec2::splat(-0.32),
        glam::UVec2::splat(4),
        0,
        0,
        acacia_tilemap::Projection::Orthogonal,
    );
    occupy_tile(&mut r, lower, 2, 2);

    // Upper map on layer 5 with cell (2, 2) EMPTY (cell (0, 0) occupied
    // elsewhere so the map is hydrated, just transparent at the click).
    let upper = spawn_tilemap_node(
        &mut r,
        "upper",
        Vec2::splat(-0.32),
        glam::UVec2::splat(4),
        5,
        0,
        acacia_tilemap::Projection::Orthogonal,
    );
    occupy_tile(&mut r, upper, 0, 0);
    r.configure_editor_camera_2d();

    // The empty top cell falls through to the lower map's occupied cell.
    assert_eq!(
        r.pick_node_at(128.0, 128.0).as_deref(),
        Some("lower"),
        "top layer's empty cell must not steal the pick from the lower map"
    );

    // Where the upper map IS occupied (cell 0,0, world centre -0.24,-0.24)
    // it wins on its higher layer.
    let on_upper = world_to_pixel(&r, Vec2::splat(-0.24));
    assert_eq!(
        r.pick_node_at(on_upper.x, on_upper.y).as_deref(),
        Some("upper"),
        "upper map's occupied cell wins on the higher sort layer"
    );
}

/// World-space centre of isometric cell `(gx, gy)` for a map whose
/// `(0, 0)` tile centre sits at `origin`, using the live test ppu and the
/// given pixel tile size. Mirrors the shader's iso placement
/// `origin + ((gx − gy)·tw/2, −(gx + gy)·th/2)` so the editor iso tests can
/// aim clicks at exact cell centres / edges.
fn iso_cell_center(r: &ViewportRenderer, origin: Vec2, tile_px: u32, gx: i32, gy: i32) -> Vec2 {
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

#[test]
fn pick_2d_isometric_cell_centers_resolve_to_their_cell() {
    // Cell-precise iso picking: a click on a cell's diamond centre selects
    // that cell only when it is occupied; an empty cell centre misses even
    // though it sits well inside the layer's axis-aligned AABB (the old
    // fallback would have hit it).
    let origin = Vec2::splat(-0.32);
    let mut r = ViewportRenderer::new(256, 256);
    let iso = spawn_tilemap_node(
        &mut r,
        "iso",
        origin,
        glam::UVec2::splat(4),
        0,
        0,
        acacia_tilemap::Projection::Isometric,
    );
    // Occupy a handful of cells spread across the diamond.
    occupy_tile(&mut r, iso, 1, 1);
    occupy_tile(&mut r, iso, 3, 0);
    occupy_tile(&mut r, iso, 0, 3);
    r.configure_editor_camera_2d();

    for (gx, gy) in [(1, 1), (3, 0), (0, 3)] {
        let p = world_to_pixel(&r, iso_cell_center(&r, origin, 16, gx, gy));
        assert_eq!(
            r.pick_node_at(p.x, p.y).as_deref(),
            Some("iso"),
            "occupied iso cell ({gx},{gy}) centre must hit"
        );
    }
    // An EMPTY cell centre misses despite being inside the AABB.
    let empty = world_to_pixel(&r, iso_cell_center(&r, origin, 16, 2, 2));
    assert_eq!(
        r.pick_node_at(empty.x, empty.y),
        None,
        "empty iso cell centre must not pick (cell-precise, not AABB)"
    );
    // Far outside the layer -> miss.
    let outside = world_to_pixel(&r, Vec2::new(2.0, 2.0));
    assert_eq!(r.pick_node_at(outside.x, outside.y), None);
}

#[test]
fn pick_2d_isometric_diamond_neighbor_does_not_steal_click() {
    // Regression: the AABB fallback let a click inside an occupied cell's
    // diamond — but inside a *bounding-box neighbour's* AABB — resolve to
    // the wrong layer/cell. Here only cell (2, 1) is occupied. A point just
    // inside (2, 1)'s diamond, sitting in the +x quadrant toward bbox
    // neighbour (2, 0)/(3, 1), must still resolve to (2, 1) and hit; the
    // matching point past the diamond edge (which lands on an empty
    // neighbour) must miss.
    let origin = Vec2::splat(-0.32);
    let mut r = ViewportRenderer::new(256, 256);
    let iso = spawn_tilemap_node(
        &mut r,
        "iso",
        origin,
        glam::UVec2::splat(4),
        0,
        0,
        acacia_tilemap::Projection::Isometric,
    );
    occupy_tile(&mut r, iso, 2, 1);
    r.configure_editor_camera_2d();

    let centre = iso_cell_center(&r, origin, 16, 2, 1);
    let ppu = r.pixels_per_unit();
    let t = 16.0 / ppu;
    // Just inside the diamond toward +x (90% of the way to the right
    // vertex at (+tw/2, 0)) -> still cell (2, 1) -> hit.
    let inside = world_to_pixel(&r, centre + Vec2::new(0.45 * t, 0.0));
    assert_eq!(
        r.pick_node_at(inside.x, inside.y).as_deref(),
        Some("iso"),
        "point inside (2,1)'s diamond stays on (2,1)"
    );
    // Past the right vertex (110% of the way) -> diamond of empty neighbour
    // -> miss, where the old AABB fallback would have hit the layer.
    let past = world_to_pixel(&r, centre + Vec2::new(0.55 * t, 0.0));
    assert_eq!(
        r.pick_node_at(past.x, past.y),
        None,
        "point past (2,1)'s diamond edge lands on an empty neighbour -> miss"
    );
}

#[test]
fn pick_2d_isometric_empty_diamond_falls_through_to_lower_layer() {
    // The dogfood scenario in iso form: an upper iso layer whose clicked
    // diamond is empty must fall through to a lower iso layer occupied at
    // that same cell, instead of the upper layer's AABB stealing the pick.
    let origin = Vec2::splat(-0.32);
    let mut r = ViewportRenderer::new(256, 256);
    let lower = spawn_tilemap_node(
        &mut r,
        "lower",
        origin,
        glam::UVec2::splat(4),
        0,
        0,
        acacia_tilemap::Projection::Isometric,
    );
    occupy_tile(&mut r, lower, 2, 2);
    let upper = spawn_tilemap_node(
        &mut r,
        "upper",
        origin,
        glam::UVec2::splat(4),
        5,
        0,
        acacia_tilemap::Projection::Isometric,
    );
    // Upper is hydrated but its (2, 2) diamond is empty.
    occupy_tile(&mut r, upper, 0, 0);
    r.configure_editor_camera_2d();

    let on_22 = world_to_pixel(&r, iso_cell_center(&r, origin, 16, 2, 2));
    assert_eq!(
        r.pick_node_at(on_22.x, on_22.y).as_deref(),
        Some("lower"),
        "upper iso layer's empty diamond must not steal the pick"
    );
}

#[test]
fn pick_2d_sprite_over_tilemap_higher_layer_wins() {
    let mut r = ViewportRenderer::new(256, 256);

    // Tilemap on layer 0, centered on origin.
    let map_entity = r.app.world.spawn();
    r.app.world.add_component(
        map_entity,
        GlobalTransform2D {
            position: Vec2::splat(-0.32),
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );
    let tilemap = acacia_tilemap::Tilemap2D::empty(
        loaded_tileset_2d(glam::UVec2::splat(16)),
        Handle::<acacia_tilemap::TileData>::new(AssetId::new()),
        acacia_tilemap::RectInt::new(glam::IVec2::ZERO, glam::IVec2::splat(4)),
        0,
        0,
    );
    r.app.world.add_component(map_entity, tilemap);
    r.entity_to_node.insert(map_entity, "map".to_string());

    // Sprite on layer 1, overlapping the tilemap at the origin.
    let sprite =
        acacia_render2d::SpriteRenderer::new(loaded_sprite_2d(64.0, 100.0, Vec2::splat(0.5)))
            .with_sort_layer(1);
    spawn_sprite_node(&mut r, "sprite", Vec2::ZERO, sprite);
    r.configure_editor_camera_2d();

    assert_eq!(
        r.pick_node_at(128.0, 128.0).as_deref(),
        Some("sprite"),
        "the higher-layer sprite wins over the tilemap underneath"
    );
}
