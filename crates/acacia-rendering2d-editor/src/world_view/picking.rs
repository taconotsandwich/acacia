//! Picking the World View's sprites and world-space canvases in its 2D
//! layer, and the sprite quads its selection frames.

use acacia_core::engine::ToGlam;
use std::collections::HashMap;
use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::{Active, World, WorldTransform2D};
use acacia_editor_host::viewport_contract::world_space_canvases;
use acacia_editor_host::world_view::extensions::{
    WorldViewContext, WorldViewExtension, WorldViewExtensionProvider, WorldViewPickOrder, keep_world_view_hit,
    resolve_world_view_asset,
};
use acacia_render2d::{Sprite, SpriteRenderer, TextureAtlas};
use glam::Vec2;

use super::geometry::{SpriteQuad, canvas2d_world_hit};

/// Offer every visible, loaded sprite whose quad holds `world_pt` to
/// `consider`, keyed by the order the 2D pass draws it in. Picking has no
/// frame's atlas table, so the key encodes atlas index 0.
fn consider_sprites(
    world: &World,
    entity_to_node: &HashMap<Entity, String>,
    world_pt: Vec2,
    consider: &mut impl FnMut(WorldViewPickOrder, Entity),
) {
    world.for_each_instance::<SpriteRenderer>(Active, |entity, sprite_renderer| {
        if !sprite_renderer.is_visible() || !entity_to_node.contains_key(&entity) {
            return;
        }
        let Some((quad, atlas)) = place_sprite(world, entity, sprite_renderer) else {
            return;
        };
        if quad.contains(world_pt) {
            let sort_key = acacia_render2d::sprite_sort_key(
                world,
                entity,
                sprite_renderer,
                quad.transform.position().to_glam(),
                &atlas,
                0,
            );
            consider(WorldViewPickOrder::Painter(sort_key), entity);
        }
    });
}

/// Where the render path places `entity`'s sprite, with the atlas its sort
/// key names. `None` while the sprite or its atlas is unloaded: invisible
/// content must not pick.
fn place_sprite(
    world: &World,
    entity: Entity,
    sprite_renderer: &SpriteRenderer,
) -> Option<(SpriteQuad, Arc<TextureAtlas>)> {
    let transform = *world.get_component::<WorldTransform2D>(entity)?;
    let sprite = resolve_pick_sprite(world, entity, sprite_renderer)?;
    let atlas = resolve_world_view_asset(world, acacia_render2d::engine::sprite_atlas_handle(&sprite))?;
    // Effective pivot follows the render path: the asset's baked pivot for
    // `PivotMode::Asset`, else the renderer's override.
    let pivot = match sprite_renderer.pivot_mode() {
        acacia_render2d::PivotMode::Override(pivot) => pivot,
        _ => sprite.pivot(),
    };
    let size = acacia_render2d::engine::effective_sprite_size_world(sprite_renderer, &sprite);
    Some((
        SpriteQuad {
            transform,
            size,
            pivot: pivot.to_glam(),
        },
        atlas,
    ))
}

/// Resolve the effective, loaded sprite for picking, mirroring the render
/// feature: a `SpriteAnimator` frame override takes precedence over the renderer's
/// authored sprite, and bare world handles fall back through the `AssetServer`'s
/// canonical table / catalog. Returns `None` when the sprite is not loaded —
/// invisible content must not pick, and the caller skips an unloaded atlas
/// for the same reason.
pub(super) fn resolve_pick_sprite(
    world: &World,
    entity: Entity,
    sprite_renderer: &SpriteRenderer,
) -> Option<Arc<Sprite>> {
    #[cfg(not(feature = "animation2d"))]
    let _ = entity;
    #[cfg(feature = "animation2d")]
    let handle = world
        .get_component::<acacia_animation2d::SpriteAnimator>(entity)
        .and_then(|animator| acacia_animation2d::engine::animator_current_sprite(&animator))
        .unwrap_or_else(|| acacia_render2d::engine::sprite_renderer_handle(sprite_renderer).clone());
    #[cfg(not(feature = "animation2d"))]
    let handle = acacia_render2d::engine::sprite_renderer_handle(sprite_renderer).clone();
    resolve_world_view_asset(world, &handle)
}

fn pick_2d_in(
    world: &World,
    entity_to_node: &HashMap<Entity, String>,
    point: Vec2,
) -> Option<(WorldViewPickOrder, Entity)> {
    let mut best = None;
    consider_sprites(world, entity_to_node, point, &mut |key, entity| {
        keep_world_view_hit(&mut best, key, entity)
    });
    for canvas in world_space_canvases(world, Active) {
        if !entity_to_node.contains_key(&canvas.entity) {
            continue;
        }
        let Some(transform) = canvas
            .placement
            .and_then(|entity| world.get_component::<WorldTransform2D>(entity))
        else {
            continue;
        };
        if canvas2d_world_hit(point, &transform, canvas.world_size) {
            let sort_key = acacia_render::sort_key::encode(
                canvas.sort_layer,
                true,
                canvas.sort_order,
                0.0,
                acacia_render::sort_key::MAX_ATLAS_INDEX,
                0x7FFF,
            );
            keep_world_view_hit(&mut best, WorldViewPickOrder::Painter(sort_key), canvas.entity);
        }
    }
    best
}

fn sprite_at_in(world: &World, entity_to_node: &HashMap<Entity, String>, point: Vec2) -> Option<Entity> {
    let mut best = None;
    consider_sprites(world, entity_to_node, point, &mut |key, entity| {
        keep_world_view_hit(&mut best, key, entity)
    });
    best.map(|(_, entity)| entity)
}

fn sprite_corners_in(world: &World, entity: Entity) -> Option<[Vec2; 4]> {
    let sprite_renderer = world.get_component::<SpriteRenderer>(entity)?;
    let (quad, _) = place_sprite(world, entity, &sprite_renderer)?;
    Some(quad.corners())
}

/// Picks the sprites and world-space canvases of the 2D layer.
struct SpritePicking;

impl WorldViewExtension for SpritePicking {
    fn pick_2d(&self, context: &WorldViewContext<'_>, point: Vec2) -> Option<(WorldViewPickOrder, Entity)> {
        pick_2d_in(context.world, context.entity_to_node, point)
    }

    fn sprite_at(&self, context: &WorldViewContext<'_>, point: Vec2) -> Option<Entity> {
        sprite_at_in(context.world, context.entity_to_node, point)
    }

    fn sprite_corners(&self, context: &WorldViewContext<'_>, entity: Entity) -> Option<[Vec2; 4]> {
        sprite_corners_in(context.world, entity)
    }
}

const SPRITE_PICKING: WorldViewExtensionProvider = WorldViewExtensionProvider {
    package: "acacia-rendering2d",
    order: 50,
    create: || Box::new(SpritePicking),
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(SPRITE_PICKING);
}

#[cfg(test)]
#[path = "../tests/world_view/picking.rs"]
mod tests;
