use acacia_core::{Asset, Entity};
use acacia_ecs::{Active, GlobalTransform2D};
use acacia_loader::{AssetServer, Handle};
use acacia_render::ScreenSize;
use glam::Vec2;

use super::picking2d_geometry::SpriteQuad;
use super::picking2d_geometry::canvas2d_world_hit;
#[cfg(feature = "editor-package-acacia-terrain2d")]
use super::picking2d_geometry::terrain2d_world_hit;
#[cfg(feature = "editor-package-acacia-tilemap")]
use super::picking2d_geometry::tilemap_world_hit;
use crate::viewport_contract::world_space_canvases;
use crate::world_view::extensions::{
    WORLD_VIEW_EXTENSIONS, WorldViewContext, WorldViewExtension, WorldViewExtensionProvider,
};

/// Draw-order key for 2D picking. Larger means drawn later (visually on top),
/// so picking the maximum key returns the topmost hit.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Pick2dKey {
    /// A sprite, tilemap or Terrain2D, by the sort key the 2D pass draws it
    /// in. Picking has no frame's atlas table, so it encodes atlas index 0.
    Painter(u128),
    /// A world-space canvas, which the UI draws after the 2D pass.
    Canvas(i32),
}

/// The topmost node of the 2D layer under device pixel `(x, y)`, through the
/// editor 2D camera.
pub(super) fn pick_node_at(renderer: &WorldViewContext<'_>, x: f32, y: f32) -> Option<String> {
    let camera_entity = renderer.info.editor_camera_2d?;
    let camera = renderer
        .world
        .get_component::<acacia_render2d::Camera2D>(camera_entity)
        .map(|camera| *camera)?;
    let cam_position = renderer.projection.camera2d_position(camera_entity);
    let screen = ScreenSize {
        width: renderer.info.width,
        height: renderer.info.height,
    };
    let ppu = renderer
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
        .world
        .for_each_instance::<acacia_tilemap::Tilemap2D>(Active, |entity, tilemap| {
            if !renderer.entity_to_node.contains_key(&entity) {
                return;
            }
            let Some(transform) = renderer.world.get_component::<GlobalTransform2D>(entity) else {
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
        .world
        .for_each_instance::<acacia_terrain::terrain2d::Terrain2D>(Active, |entity, terrain| {
            if !renderer.entity_to_node.contains_key(&entity) {
                return;
            }
            let Some(cache) = renderer
                .world
                .get_component::<acacia_terrain::terrain2d::ShapeMeshCache>(entity)
            else {
                return;
            };
            // The render path draws a Terrain2D without a transform at the
            // origin, so picking places it there too.
            let transform = renderer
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

    for canvas in world_space_canvases(renderer.world, Active) {
        if !renderer.entity_to_node.contains_key(&canvas.entity) {
            continue;
        }
        let Some(transform) = canvas
            .placement
            .and_then(|entity| renderer.world.get_component::<GlobalTransform2D>(entity))
        else {
            continue;
        };
        if canvas2d_world_hit(world_pt, &transform, canvas.world_size) {
            consider(Pick2dKey::Canvas(canvas.sort_order), canvas.entity);
        }
    }

    let (_, entity) = best?;
    renderer.entity_to_node.get(&entity).cloned()
}

/// The topmost sprite whose quad holds `world_pt` of the z = 0 plane.
pub(super) fn topmost_sprite_at(renderer: &WorldViewContext<'_>, world_pt: Vec2) -> Option<Entity> {
    let mut best = None;
    consider_sprites(renderer, world_pt, &mut |key, entity| {
        keep_topmost(&mut best, key, entity)
    });
    best.map(|(_, entity)| entity)
}

/// The world corners of `entity`'s sprite quad, when it has a loaded sprite.
pub(super) fn sprite_corners(renderer: &WorldViewContext<'_>, entity: Entity) -> Option<[Vec2; 4]> {
    let sprite_renderer = renderer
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
    renderer: &WorldViewContext<'_>,
    world_pt: Vec2,
    consider: &mut impl FnMut(Pick2dKey, Entity),
) {
    renderer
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
                    renderer.world,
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
    renderer: &WorldViewContext<'_>,
    entity: Entity,
    sprite_renderer: &acacia_render2d::SpriteRenderer,
) -> Option<(SpriteQuad, std::sync::Arc<acacia_render2d::TextureAtlas>)> {
    let transform = *renderer.world.get_component::<GlobalTransform2D>(entity)?;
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
    renderer: &WorldViewContext<'_>,
    entity: Entity,
    sprite_renderer: &acacia_render2d::SpriteRenderer,
) -> Option<std::sync::Arc<acacia_render2d::Sprite>> {
    #[cfg(not(feature = "editor-package-acacia-animation2d"))]
    let _ = entity;
    #[cfg(feature = "editor-package-acacia-animation2d")]
    let handle = renderer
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
    renderer: &WorldViewContext<'_>,
    tilemap: &acacia_tilemap::Tilemap2D,
) -> Option<glam::UVec2> {
    resolve_loaded_handle(renderer, tilemap.tileset()).map(|tileset| tileset.tile_size)
}

/// Resolve an asset handle to its loaded payload, falling back through the
/// `AssetServer`'s canonical handle table (or a catalog load) for bare
/// world-authored handles. Returns `None` while the asset is unloaded.
fn resolve_loaded_handle<A: Asset>(
    renderer: &WorldViewContext<'_>,
    handle: &Handle<A>,
) -> Option<std::sync::Arc<A>> {
    if let Some(asset) = handle.get() {
        return Some(asset);
    }
    let server = renderer.world.get_resource::<AssetServer>()?;
    let canonical = server.get_handle::<A>(handle.id()).or_else(|| {
        server
            .has_catalog_entry(handle.id())
            .then(|| server.load::<A>(handle.id()))
    })?;
    canonical.get()
}

struct PickingExtension;

impl WorldViewExtension for PickingExtension {
    fn pick_2d(&self, context: &WorldViewContext<'_>, point: Vec2) -> Option<String> {
        pick_node_at(context, point.x, point.y)
    }

    fn sprite_at(&self, context: &WorldViewContext<'_>, point: Vec2) -> Option<Entity> {
        topmost_sprite_at(context, point)
    }

    fn sprite_corners(&self, context: &WorldViewContext<'_>, entity: Entity) -> Option<[Vec2; 4]> {
        sprite_corners(context, entity)
    }
}

#[linkme::distributed_slice(WORLD_VIEW_EXTENSIONS)]
static PICKING: WorldViewExtensionProvider = WorldViewExtensionProvider {
    package: "acacia-rendering2d",
    order: 50,
    create: || Box::new(PickingExtension),
};
