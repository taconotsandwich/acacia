use acacia_core::{Asset, Entity};
use acacia_ecs::{Active, GlobalTransform2D};
use acacia_loader::{AssetServer, Handle};
use acacia_render::ScreenSize;
use glam::Vec2;

use super::ViewportRenderer;
use super::picking2d_geometry::SpriteQuad;
#[cfg(feature = "editor-package-acacia-ui")]
use super::picking2d_geometry::canvas2d_world_hit;
#[cfg(feature = "editor-package-acacia-terrain2d")]
use super::picking2d_geometry::terrain2d_world_hit;
#[cfg(feature = "editor-package-acacia-tilemap")]
use super::picking2d_geometry::tilemap_world_hit;

/// Draw-order key for 2D picking. Larger means drawn later (visually on top),
/// so picking the maximum key returns the topmost hit.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Pick2dKey {
    /// A sprite, tilemap or Terrain2D, by the sort key the 2D pass draws it
    /// in. Picking has no frame's atlas table, so it encodes atlas index 0.
    Painter(u128),
    /// A world-space canvas, which the UI draws after the 2D pass.
    #[cfg(feature = "editor-package-acacia-ui")]
    Canvas(i32),
}

/// The topmost node of the 2D layer under device pixel `(x, y)`, through the
/// editor 2D camera.
pub(super) fn pick_node_at(renderer: &ViewportRenderer, x: f32, y: f32) -> Option<String> {
    let camera = renderer
        .app
        .world
        .get_component::<acacia_render2d::Camera2D>(renderer.editor_camera_2d)
        .map(|camera| *camera)?;
    let cam_position = renderer.camera2d_position(renderer.editor_camera_2d);
    let screen = ScreenSize {
        width: renderer.width,
        height: renderer.height,
    };
    let ppu = renderer
        .app
        .world
        .get_resource::<acacia_render2d::PixelsPerUnit>()
        .map(|ppu| *ppu)
        .unwrap_or_default();
    let world_pt =
        acacia_render2d::screen_to_world(&camera, cam_position, Vec2::new(x, y), &screen, &ppu);

    // Topmost-wins: track the hit with the largest draw-order key, so the
    // entity that renders on top is the one that picks. The entity is the
    // final, deterministic tiebreak.
    let mut best: Option<(Pick2dKey, Entity)> = None;
    let mut consider = |key: Pick2dKey, entity: Entity| keep_topmost(&mut best, key, entity);

    consider_sprites(renderer, world_pt, &mut consider);

    #[cfg(feature = "editor-package-acacia-tilemap")]
    renderer
        .app
        .world
        .for_each_instance::<acacia_tilemap::Tilemap2D>(Active, |entity, tilemap| {
            if !renderer.entity_to_node.contains_key(&entity) {
                return;
            }
            let Some(transform) = renderer
                .app
                .world
                .get_component::<GlobalTransform2D>(entity)
            else {
                return;
            };
            let Some(tile_size) = resolve_pick_tile_size(renderer, tilemap) else {
                return;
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
                let sort_key = acacia_tilemap::encode_tilemap_sort_key(
                    tilemap.sort_layer,
                    tilemap.sort_order,
                    0,
                );
                consider(Pick2dKey::Painter(sort_key), entity);
            }
        });

    #[cfg(feature = "editor-package-acacia-terrain2d")]
    renderer
        .app
        .world
        .for_each_instance::<acacia_terrain::terrain2d::Terrain2D>(Active, |entity, terrain| {
            if !renderer.entity_to_node.contains_key(&entity) {
                return;
            }
            let Some(cache) = renderer
                .app
                .world
                .get_component::<acacia_terrain::terrain2d::ShapeMeshCache>(entity)
            else {
                return;
            };
            // The render path draws a Terrain2D without a transform at the
            // origin, so picking places it there too.
            let transform = renderer
                .app
                .world
                .get_component::<GlobalTransform2D>(entity)
                .map(|transform| *transform)
                .unwrap_or_default();
            if terrain2d_world_hit(world_pt, &transform, &cache.mesh) {
                let sort_key = acacia_render2d::sort_key::encode(
                    terrain.sort_layer,
                    true,
                    terrain.sort_order,
                    0.0,
                    0,
                    0,
                );
                consider(Pick2dKey::Painter(sort_key), entity);
            }
        });

    #[cfg(feature = "editor-package-acacia-ui")]
    {
        renderer
            .app
            .world
            .for_each_instance::<acacia_ui::UICanvas>(Active, |entity, canvas| {
                if canvas.mode != acacia_ui::RenderMode::WorldSpace
                    || !renderer.entity_to_node.contains_key(&entity)
                {
                    return;
                }
                let Some(transform) = renderer.canvas_world_placement_transform_2d(canvas) else {
                    return;
                };
                if canvas2d_world_hit(world_pt, &transform, canvas.world_size) {
                    consider(Pick2dKey::Canvas(canvas.sort_order), entity);
                }
            });
    }

    let (_, entity) = best?;
    renderer.entity_to_node.get(&entity).cloned()
}

/// The topmost sprite whose quad holds `world_pt` of the z = 0 plane.
pub(super) fn topmost_sprite_at(renderer: &ViewportRenderer, world_pt: Vec2) -> Option<Entity> {
    let mut best = None;
    consider_sprites(renderer, world_pt, &mut |key, entity| {
        keep_topmost(&mut best, key, entity)
    });
    best.map(|(_, entity)| entity)
}

/// The world corners of `entity`'s sprite quad, when it has a loaded sprite.
pub(super) fn sprite_corners(renderer: &ViewportRenderer, entity: Entity) -> Option<[Vec2; 4]> {
    let sprite_renderer = renderer
        .app
        .world
        .get_component::<acacia_render2d::SpriteRenderer>(entity)?;
    let (quad, _) = place_sprite(renderer, entity, &sprite_renderer)?;
    Some(quad.corners())
}

fn keep_topmost(best: &mut Option<(Pick2dKey, Entity)>, key: Pick2dKey, entity: Entity) {
    if best.is_none_or(|best| (key, entity) > best) {
        *best = Some((key, entity));
    }
}

/// Offer every visible, loaded sprite whose quad holds `world_pt` to
/// `consider`, keyed by the order the 2D pass draws it in.
fn consider_sprites(
    renderer: &ViewportRenderer,
    world_pt: Vec2,
    consider: &mut impl FnMut(Pick2dKey, Entity),
) {
    renderer
        .app
        .world
        .for_each_instance::<acacia_render2d::SpriteRenderer>(Active, |entity, sprite_renderer| {
            if !sprite_renderer.is_visible() || !renderer.entity_to_node.contains_key(&entity) {
                return;
            }
            let Some((quad, atlas)) = place_sprite(renderer, entity, sprite_renderer) else {
                return;
            };
            if quad.contains(world_pt) {
                let sort_key = acacia_render2d::sprite_sort_key(
                    &renderer.app.world,
                    entity,
                    sprite_renderer,
                    quad.transform.position,
                    &atlas,
                    0,
                );
                consider(Pick2dKey::Painter(sort_key), entity);
            }
        });
}

/// Where the render path places `entity`'s sprite, with the atlas its sort
/// key names. `None` while the sprite or its atlas is unloaded: invisible
/// content must not pick.
fn place_sprite(
    renderer: &ViewportRenderer,
    entity: Entity,
    sprite_renderer: &acacia_render2d::SpriteRenderer,
) -> Option<(SpriteQuad, std::sync::Arc<acacia_render2d::TextureAtlas>)> {
    let transform = *renderer
        .app
        .world
        .get_component::<GlobalTransform2D>(entity)?;
    let sprite = resolve_pick_sprite(renderer, entity, sprite_renderer)?;
    let atlas = resolve_loaded_handle(renderer, &sprite.atlas)?;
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
    let size = Vec2::new(sprite.rect.width() / ppu_s, sprite.rect.height() / ppu_s);
    Some((
        SpriteQuad {
            transform,
            size,
            pivot,
        },
        atlas,
    ))
}

/// Resolve the effective, loaded sprite for picking, mirroring the render
/// feature: an `Animator2D` frame override takes precedence over the renderer's
/// authored sprite, and bare world handles fall back through the `AssetServer`'s
/// canonical table / catalog. Returns `None` when the sprite is not loaded —
/// invisible content must not pick, and the caller skips an unloaded atlas
/// for the same reason.
fn resolve_pick_sprite(
    renderer: &ViewportRenderer,
    entity: Entity,
    sprite_renderer: &acacia_render2d::SpriteRenderer,
) -> Option<std::sync::Arc<acacia_render2d::Sprite>> {
    #[cfg(not(feature = "editor-package-acacia-animation2d"))]
    let _ = entity;
    #[cfg(feature = "editor-package-acacia-animation2d")]
    let handle = renderer
        .app
        .world
        .get_component::<acacia_animation2d::Animator2D>(entity)
        .and_then(|animator| animator.current_sprite())
        .unwrap_or_else(|| sprite_renderer.sprite.clone());
    #[cfg(not(feature = "editor-package-acacia-animation2d"))]
    let handle = sprite_renderer.sprite.clone();
    resolve_loaded_handle(renderer, &handle)
}

/// Resolve the tilemap's tile size in pixels through its tileset, mirroring the
/// render path's canonical-handle fallback. Returns `None` when the tileset
/// asset is not loaded.
#[cfg(feature = "editor-package-acacia-tilemap")]
fn resolve_pick_tile_size(
    renderer: &ViewportRenderer,
    tilemap: &acacia_tilemap::Tilemap2D,
) -> Option<glam::UVec2> {
    resolve_loaded_handle(renderer, tilemap.tileset()).map(|tileset| tileset.tile_size)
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
