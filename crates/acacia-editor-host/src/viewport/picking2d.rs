use acacia_core::{Asset, Entity};
use acacia_ecs::{GlobalTransform2D, IncludeInactive};
use acacia_loader::{AssetServer, Handle};
use acacia_render::ScreenSize;
use glam::Vec2;

#[cfg(feature = "editor-package-acacia-ui")]
use super::picking2d_geometry::canvas2d_world_hit;
use super::picking2d_geometry::sprite_world_hit;
#[cfg(feature = "editor-package-acacia-tilemap")]
use super::picking2d_geometry::tilemap_world_hit;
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

    // Topmost-wins: track the hit with the largest draw-order key. The key
    // mirrors the sprite/tilemap sort encoding (layer, then order) so the
    // entity that renders on top is the one that picks; the entity id is the
    // final, deterministic tiebreak.
    let mut best: Option<(Pick2dKey, Entity)> = None;
    let mut consider = |key: Pick2dKey, entity: Entity| {
        if best.is_none_or(|(best_key, _)| key > best_key) {
            best = Some((key, entity));
        }
    };

    renderer
        .app
        .world
        .for_each_instance::<acacia_render2d::SpriteRenderer>(
            IncludeInactive,
            |entity, sprite_renderer| {
                if !sprite_renderer.is_visible() || !renderer.entity_to_node.contains_key(&entity) {
                    return;
                }
                let Some(transform) = renderer
                    .app
                    .world
                    .get_component::<GlobalTransform2D>(entity)
                else {
                    return;
                };
                let Some(sprite) = resolve_pick_sprite(renderer, entity, sprite_renderer) else {
                    return;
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
            },
        );

    #[cfg(feature = "editor-package-acacia-tilemap")]
    renderer
        .app
        .world
        .for_each_instance::<acacia_tilemap::Tilemap2D>(IncludeInactive, |entity, tilemap| {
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
                consider(
                    Pick2dKey::new(tilemap.sort_layer, tilemap.sort_order, entity),
                    entity,
                );
            }
        });

    #[cfg(feature = "editor-package-acacia-ui")]
    {
        renderer.app.world.for_each_instance::<acacia_ui::UICanvas>(
            IncludeInactive,
            |entity, canvas| {
                if canvas.mode != acacia_ui::RenderMode::WorldSpace
                    || !renderer.entity_to_node.contains_key(&entity)
                {
                    return;
                }
                let Some(transform) = renderer.canvas_world_placement_transform_2d(canvas) else {
                    return;
                };
                if canvas2d_world_hit(world_pt, &transform, canvas.world_size) {
                    consider(Pick2dKey::new(u8::MAX, canvas.sort_order, entity), entity);
                }
            },
        );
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
    sprite_renderer: &acacia_render2d::SpriteRenderer,
) -> Option<std::sync::Arc<acacia_render2d::Sprite>> {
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
