use acacia_core::{Asset, Entity};
use acacia_ecs::GlobalTransform2D;
use acacia_loader::{AssetServer, Handle};
use acacia_render::ScreenSize;
use glam::Vec2;

use super::ViewportRenderer;

/// Draw-order key for 2D picking. Larger means drawn later (visually on top),
/// so picking the maximum key returns the topmost hit. Mirrors the sprite +
/// tilemap sort encoding (`acacia_render2d::sort_key`): `sort_layer` dominates,
/// then `order`; the entity id is a deterministic final tiebreak for hits that
/// share a layer and order.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Pick2dKey {
    layer: u8,
    order: i32,
    entity: Entity,
}

impl Pick2dKey {
    fn new(layer: u8, order: impl Into<i32>, entity: Entity) -> Self {
        Self {
            layer,
            order: order.into(),
            entity,
        }
    }
}

pub(super) fn pick_node_at(renderer: &ViewportRenderer, x: f32, y: f32) -> Option<String> {
    let camera = renderer
        .app
        .world
        .get_component::<acacia_render2d::Camera2D>(renderer.editor_camera_2d)
        .copied()?;
    let cam_position = renderer.camera2d_position(renderer.editor_camera_2d);
    let screen = ScreenSize {
        width: renderer.width,
        height: renderer.height,
    };
    let ppu = renderer
        .app
        .world
        .get_resource::<acacia_render2d::PixelsPerUnit>()
        .copied()
        .unwrap_or_default();
    let world_pt =
        acacia_render2d::screen_to_world(&camera, cam_position, Vec2::new(x, y), &screen, &ppu);

    // Topmost-wins: track the hit with the largest draw-order key. The key
    // mirrors the sprite/tilemap sort encoding (layer, then order) so the
    // entity that renders on top is the one that picks; the entity id is the
    // final, deterministic tiebreak.
    let mut best: Option<(Pick2dKey, Entity)> = None;
    let mut consider = |key: Pick2dKey, entity: Entity| {
        if best.map_or(true, |(best_key, _)| key > best_key) {
            best = Some((key, entity));
        }
    };

    for (entity, sprite_renderer) in renderer
        .app
        .world
        .iter_all_instances::<acacia_render2d::SpriteRenderer2D>()
    {
        if !sprite_renderer.is_visible() || !renderer.entity_to_node.contains_key(&entity) {
            continue;
        }
        let Some(transform) = renderer
            .app
            .world
            .get_component::<GlobalTransform2D>(entity)
        else {
            continue;
        };
        let Some(sprite) = resolve_pick_sprite(renderer, entity, sprite_renderer) else {
            continue;
        };
        // Effective pivot follows the render path: the asset's baked pivot when
        // `FLAG_USE_ASSET_PIVOT` is set, else the renderer override.
        let pivot = if sprite_renderer
            .flags
            .get(acacia_render2d::FLAG_USE_ASSET_PIVOT)
        {
            sprite.pivot
        } else {
            sprite_renderer.pivot
        };
        let ppu_s = sprite.pixels_per_unit.max(f32::EPSILON);
        let sprite_size_world =
            Vec2::new(sprite.rect.width() / ppu_s, sprite.rect.height() / ppu_s);
        if sprite_world_hit(
            world_pt,
            transform.position,
            transform.rotation,
            transform.scale,
            sprite_size_world,
            pivot,
        ) {
            consider(
                Pick2dKey::new(
                    sprite_renderer.sort_layer,
                    sprite_renderer.order_in_layer,
                    entity,
                ),
                entity,
            );
        }
    }

    for (entity, tilemap) in renderer
        .app
        .world
        .iter_all_instances::<acacia_tilemap::Tilemap>()
    {
        if !renderer.entity_to_node.contains_key(&entity) {
            continue;
        }
        let Some(transform) = renderer
            .app
            .world
            .get_component::<GlobalTransform2D>(entity)
        else {
            continue;
        };
        let Some(tile_size) = resolve_pick_tile_size(renderer, tilemap) else {
            continue;
        };
        // Tilemaps honour only their transform position (rotation/scale are out
        // of scope per the 2D spec). Hit-testing is cell-precise: only an
        // occupied tile cell counts, so a higher-layer map's empty cells fall
        // through to whatever renders beneath them.
        if tilemap_world_hit(
            world_pt,
            transform.position,
            tilemap,
            tile_size,
            ppu.0.abs().max(f32::EPSILON),
        ) {
            consider(
                Pick2dKey::new(tilemap.sort_layer, tilemap.sort_order, entity),
                entity,
            );
        }
    }

    #[cfg(feature = "editor-package-acacia-ui")]
    {
        for (entity, canvas) in renderer
            .app
            .world
            .iter_all_instances::<acacia_ui::UICanvas>()
        {
            if canvas.mode != acacia_ui::RenderMode::WorldSpace
                || !renderer.entity_to_node.contains_key(&entity)
            {
                continue;
            }
            let Some(transform) = renderer.canvas_world_placement_transform_2d(canvas) else {
                continue;
            };
            if canvas2d_world_hit(world_pt, transform, canvas.world_size) {
                consider(Pick2dKey::new(u8::MAX, canvas.sort_order, entity), entity);
            }
        }
    }

    let (_, entity) = best?;
    renderer.entity_to_node.get(&entity).cloned()
}

/// Resolve the effective, loaded sprite for picking, mirroring the render
/// feature: an `Animator2D` frame override takes precedence over the renderer's
/// authored sprite, and bare world handles fall back through the `AssetServer`'s
/// canonical table / catalog. Returns `None` when the sprite is not loaded —
/// invisible content must not pick.
fn resolve_pick_sprite(
    renderer: &ViewportRenderer,
    entity: Entity,
    sprite_renderer: &acacia_render2d::SpriteRenderer2D,
) -> Option<std::sync::Arc<acacia_render2d::Sprite>> {
    let handle = renderer
        .app
        .world
        .get_component::<acacia_render2d::Animator2D>(entity)
        .and_then(|animator| animator.current_sprite())
        .unwrap_or_else(|| sprite_renderer.sprite.clone());
    resolve_loaded_handle(renderer, &handle)
}

/// Resolve the tilemap's tile size in pixels through its tileset, mirroring the
/// render path's canonical-handle fallback. Returns `None` when the tileset
/// asset is not loaded.
fn resolve_pick_tile_size(
    renderer: &ViewportRenderer,
    tilemap: &acacia_tilemap::Tilemap,
) -> Option<glam::UVec2> {
    resolve_loaded_handle(renderer, &tilemap.tileset).map(|tileset| tileset.tile_size)
}

/// Resolve an asset handle to its loaded payload, falling back through the
/// `AssetServer`'s canonical handle table (or a catalog load) for bare
/// world-authored handles. Returns `None` while the asset is unloaded.
fn resolve_loaded_handle<A: Asset>(
    renderer: &ViewportRenderer,
    handle: &Handle<A>,
) -> Option<std::sync::Arc<A>> {
    if let Some(asset) = handle.get() {
        return Some(asset);
    }
    let server = renderer.app.world.get_resource::<AssetServer>()?;
    let canonical = server.get_handle::<A>(handle.id()).or_else(|| {
        server
            .has_catalog_entry(handle.id())
            .then(|| server.load::<A>(handle.id()))
    })?;
    canonical.get()
}

/// Test whether `world_pt` lands inside a world-space UI canvas using the same
/// affine shape as the 2D guide path: local XY rectangle of `world_size`,
/// scaled and rotated by the node transform, centered at the node origin.
#[cfg(feature = "editor-package-acacia-ui")]
pub(super) fn canvas2d_world_hit(
    world_pt: Vec2,
    transform: &GlobalTransform2D,
    world_size: [f32; 2],
) -> bool {
    let half = Vec2::new(world_size[0], world_size[1]) * 0.5;
    if half.x <= f32::EPSILON || half.y <= f32::EPSILON {
        return false;
    }
    if transform.scale.x.abs() <= f32::EPSILON || transform.scale.y.abs() <= f32::EPSILON {
        return false;
    }

    let rel = world_pt - transform.position;
    let cos_r = transform.rotation.cos();
    let sin_r = transform.rotation.sin();
    let local_scaled = Vec2::new(
        cos_r * rel.x + sin_r * rel.y,
        -sin_r * rel.x + cos_r * rel.y,
    );
    let local = local_scaled / transform.scale;
    (-half.x..=half.x).contains(&local.x) && (-half.y..=half.y).contains(&local.y)
}

/// Test whether world-space point `world_pt` lands inside a sprite quad placed
/// by the render path's affine `M = T(position) · R(rotation) · S(scale ·
/// sprite_size_world)`, with the pivot subtracted in the unit-quad space
/// (`world = M · (corner - pivot)`, corners in `[0, 1]²`).
///
/// Inverts the affine to recover the sprite-local `[0, 1]²` coordinate of the
/// point and reports a hit when it falls in the unit square. Negative scale
/// (flips) is handled by the same inverse — the sign cancels in `det`.
/// Degenerate scale (`|det| < EPSILON`) is a miss.
pub(super) fn sprite_world_hit(
    world_pt: Vec2,
    position: Vec2,
    rotation: f32,
    scale: Vec2,
    sprite_size_world: Vec2,
    pivot: Vec2,
) -> bool {
    let cos_r = rotation.cos();
    let sin_r = rotation.sin();
    let sx = scale.x * sprite_size_world.x;
    let sy = scale.y * sprite_size_world.y;
    let det = sx * sy;
    if det.abs() < f32::EPSILON {
        return false;
    }
    let rel = world_pt - position;
    // Inverse of M's linear part applied to `rel`, plus the pivot, recovers the
    // unit-quad coordinate `q`. M = [[cos*sx, -sin*sy], [sin*sx, cos*sy]].
    let q_x = (cos_r * sy * rel.x + sin_r * sy * rel.y) / det + pivot.x;
    let q_y = (-sin_r * sx * rel.x + cos_r * sx * rel.y) / det + pivot.y;
    (0.0..=1.0).contains(&q_x) && (0.0..=1.0).contains(&q_y)
}

/// Map a world-space point to the in-bounds grid cell that owns it, for either
/// tilemap projection. This is the single inverse of the render path's
/// cell-to-world placement, shared by every world-to-cell consumer.
pub(super) fn world_to_cell(
    world_pt: Vec2,
    origin: Vec2,
    size: glam::UVec2,
    tile_size_px: glam::UVec2,
    ppu: f32,
    projection: acacia_tilemap::Projection,
) -> Option<glam::UVec2> {
    if size.x == 0 || size.y == 0 || tile_size_px.x == 0 || tile_size_px.y == 0 {
        return None;
    }
    let tw = tile_size_px.x as f32 / ppu;
    let th = tile_size_px.y as f32 / ppu;
    if tw <= 0.0 || th <= 0.0 {
        return None;
    }
    let local = world_pt - origin;

    // Delegate to the shared projection inverse (`Projection::cell_from_local`)
    // so the editor picker uses the exact cell-to-world math the tilemap
    // renderer and collider placement use.
    let cell = projection.cell_from_local(local, Vec2::new(tw, th));
    let (cx, cy) = (cell.x as i64, cell.y as i64);

    // Bounds-check in `i64`: a negative grid coordinate is rejected here and can
    // never wrap into a spurious in-range cell during the `u32` cast below.
    if cx < 0 || cy < 0 || cx >= size.x as i64 || cy >= size.y as i64 {
        return None;
    }
    Some(glam::UVec2::new(cx as u32, cy as u32))
}

/// Test whether world-space point `world_pt` lands on an occupied tile of a
/// tilemap layer. The clicked cell is resolved by [`world_to_cell`] and the
/// test reports a hit only when that cell is in bounds and occupied.
fn tilemap_world_hit(
    world_pt: Vec2,
    origin: Vec2,
    tilemap: &acacia_tilemap::Tilemap,
    tile_size_px: glam::UVec2,
    ppu: f32,
) -> bool {
    match world_to_cell(
        world_pt,
        origin,
        tilemap.size,
        tile_size_px,
        ppu,
        tilemap.projection,
    ) {
        Some(cell) => tilemap.get_tile(cell.x, cell.y).is_some(),
        None => false,
    }
}
