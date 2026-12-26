//! Persistent per-entity polygon [`SpriteMesh`] records stored inside
//! [`SpriteGpuTable`] and culled/sorted per view in exact painter sort order.

use acacia_app::{SortLayer, SortOrder};
use acacia_core::{AssetId, Entity, FilterMode, Rect};
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_loader::Handle;
use glam::Vec2;

use crate::instance::{SpriteInstance, pack_flags_atlas, pack_region_uv, quantize_color, quantize_unorm16};
use crate::polygon_mesh::polygon_flip_transform;
use crate::render_feature::{compose_affine, effective_pivot, quad_bounds, sprite_size_world};
use crate::renderer::{SpriteFilterMode, SpriteRenderer};
use crate::sprite_asset::{Sprite, SpriteAlphaEncoding, TextureAtlas};
use crate::sprite_patches::effective_filter_mode;

use super::{SORT_MODE_ISO, SORT_MODE_YSORT, SpriteCullParams};

/// Persistent CPU record for one parallax copy of a polygon-mesh sprite.
#[derive(Clone, Debug)]
pub(crate) struct PolygonSpriteRecord {
    pub entity: Entity,
    pub copy_coord: [i32; 2],
    pub sprite_id: AssetId,
    pub sprite_handle: Handle<Sprite>,
    pub atlas_id: AssetId,
    pub atlas_index: u32,
    #[cfg(feature = "lighting-2d")]
    pub normal_index: u32,
    pub alpha_mode: SpriteAlphaEncoding,
    pub filter_override: SpriteFilterMode,
    pub effective_filter: FilterMode,
    pub layer_mask: u32,
    pub sort_layer: SortLayer,
    pub sort_order: SortOrder,
    pub sort_mode: u32,
    pub sort_pos: Vec2,
    pub translucent: bool,
    pub visible: bool,
    pub atlas_ready: bool,
    pub bounds_affine: ([f32; 3], [f32; 3]),
    pub bounds_pivot: Vec2,
    pub instance: SpriteInstance,
    pub previous: SpriteInstance,
}

/// View-culled, sort-ordered polygon sprite ready to interleave inside the
/// sprite graphics pass and `world_sprite_motion`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PreparedPolygonDraw {
    pub sort_key: u128,
    pub entity_tie: (u32, u32),
    pub copy_idx: u32,
    pub sprite_id: AssetId,
    pub atlas_index: u32,
    #[cfg(feature = "lighting-2d")]
    pub normal_index: u32,
    pub alpha_mode: SpriteAlphaEncoding,
    pub filter_mode: FilterMode,
    pub instance: SpriteInstance,
    pub previous: SpriteInstance,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_polygon_sprite_record(
    entity: Entity,
    copy_coord: [i32; 2],
    sprite_handle: Handle<Sprite>,
    renderer: &SpriteRenderer,
    transform: &WorldTransform2D,
    parallax: Vec2,
    layer_mask: u32,
    sort_mode: u32,
    sprite: &Sprite,
    atlas: &TextureAtlas,
    atlas_id: AssetId,
    atlas_index: u32,
    atlas_ready: bool,
    normal_index: u32,
    previous: Option<SpriteInstance>,
) -> PolygonSpriteRecord {
    let effective_position = transform.position() + parallax;
    let pivot = effective_pivot(renderer, sprite);
    let (scale_eff, pivot_eff) = polygon_flip_transform(transform.scale(), pivot, renderer.flip_x(), renderer.flip_y());
    let (r0, r1) = compose_affine(
        effective_position,
        transform.rotation(),
        scale_eff,
        sprite_size_world(sprite),
    );
    let aw = atlas.width.max(1) as f32;
    let ah = atlas.height.max(1) as f32;
    let region_uv = pack_region_uv(
        sprite.rect.min().x / aw,
        sprite.rect.min().y / ah,
        sprite.rect.max().x / aw,
        sprite.rect.max().y / ah,
    );
    // Flip bits stay clear on polygon instances because `polygon_flip_transform`
    // mirrors both the polygon silhouette and texture axes via signed scale.
    let instance = SpriteInstance {
        affine2_row0: r0,
        affine2_row1: r1,
        region_uv,
        pivot: [quantize_unorm16(pivot_eff.x), quantize_unorm16(pivot_eff.y)],
        color: quantize_color([renderer.color.r, renderer.color.g, renderer.color.b, renderer.color.a]),
        flags_atlas: pack_flags_atlas(false, false, atlas_index),
        fill: quantize_color([renderer.fill.r, renderer.fill.g, renderer.fill.b, renderer.fill.a]),
    };
    let previous = previous.unwrap_or(instance);
    let translucent = renderer.color.a < 1.0 - f32::EPSILON;

    #[cfg(not(feature = "lighting-2d"))]
    let _ = normal_index;
    PolygonSpriteRecord {
        entity,
        copy_coord,
        sprite_id: sprite_handle.id(),
        sprite_handle,
        atlas_id,
        atlas_index,
        #[cfg(feature = "lighting-2d")]
        normal_index,
        alpha_mode: atlas.alpha_mode,
        filter_override: renderer.filter_mode(),
        effective_filter: effective_filter_mode(renderer, atlas),
        layer_mask,
        sort_layer: renderer.sort_layer,
        sort_order: renderer.sort_order,
        sort_mode,
        sort_pos: transform.position(),
        translucent,
        visible: renderer.is_visible(),
        atlas_ready,
        bounds_affine: (r0, r1),
        bounds_pivot: pivot_eff,
        instance,
        previous,
    }
}

/// Filter and sort persistent polygon records against `params` using the exact
/// same sort key and tie-break order as `sprite_cull.wgsl`.
pub(crate) fn cull_and_sort_polygon_records<'a>(
    records: impl Iterator<Item = &'a Vec<PolygonSpriteRecord>>,
    params: &SpriteCullParams,
) -> Vec<PreparedPolygonDraw> {
    let viewport = Rect::from_min_max(
        Vec2::new(params.viewport_min_x, params.viewport_min_y),
        Vec2::new(params.viewport_max_x, params.viewport_max_y),
    );
    let mut out = Vec::new();
    for entity_copies in records {
        for (copy_idx, rec) in entity_copies.iter().enumerate() {
            if rec.layer_mask == 0 || (rec.layer_mask & params.culling_mask) == 0 {
                continue;
            }
            if !rec.visible || !rec.atlas_ready {
                continue;
            }
            if params.cull_bounds != 0 && !quad_bounds(rec.bounds_affine, rec.bounds_pivot).intersects_open(viewport) {
                continue;
            }
            let depth = match rec.sort_mode {
                SORT_MODE_YSORT => -rec.sort_pos.y,
                SORT_MODE_ISO => -(rec.sort_pos.x * params.iso_axis_x + rec.sort_pos.y * params.iso_axis_y),
                _ => 0.0,
            };
            let sort_key = acacia_render::sort_key::encode(
                rec.sort_layer,
                rec.translucent,
                rec.sort_order,
                depth,
                rec.atlas_index,
                0,
            );
            out.push(PreparedPolygonDraw {
                sort_key,
                entity_tie: (rec.entity.generation().min(0x7FFF), rec.entity.index()),
                copy_idx: copy_idx as u32,
                sprite_id: rec.sprite_id,
                atlas_index: rec.atlas_index,
                #[cfg(feature = "lighting-2d")]
                normal_index: rec.normal_index,
                alpha_mode: rec.alpha_mode,
                filter_mode: rec.effective_filter,
                instance: rec.instance,
                previous: rec.previous,
            });
        }
    }
    out.sort_unstable_by_key(|d| (d.sort_key, d.entity_tie, d.copy_idx));
    out
}
