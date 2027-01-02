//! Persistent per-entity masked [`SpriteRenderer`] records (`mask_interaction != None`)
//! stored inside [`SpriteGpuTable`] and culled/sorted per view in exact painter
//! order (supporting `Simple`, `Sliced`, `Tiled`, polygon `SpriteMesh`, parallax
//! copies, and [`crate::SortingGroup`]).

use acacia_app::{SortLayer, SortOrder};
use acacia_core::engine::EntityBits;
use acacia_core::engine::ToGlam;
use acacia_core::{AssetId, Entity, FilterMode};
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_loader::Handle;
use glam::Vec2;

use crate::instance::{SpriteInstance, pack_flags_atlas_with_layer, pack_region_uv, quantize_color, quantize_unorm16};
use crate::polygon_mesh::polygon_flip_transform;
use crate::render_feature::{compose_affine, effective_pivot, quad_bounds, sprite_size_world};
use crate::renderer::{SpriteFilterMode, SpriteRenderer};
use crate::sorting_group::{SORTING_GROUP_W1_TAG, sort_depth_bits};
use crate::sprite_asset::{Sprite, SpriteAlphaEncoding, TextureAtlas};
use crate::sprite_mask::SpriteMaskInteraction;
use crate::sprite_patches::{SpritePatch, compose_patch_affine, effective_filter_mode};

use super::groups::GroupedSlotAssignment;
use super::{SORT_MODE_ISO, SORT_MODE_YSORT, SpriteCullParams, encode_slice_boundary_key};

/// Persistent CPU record for one copy or sub-quad patch of a masked sprite.
#[derive(Clone, Debug)]
pub(crate) struct MaskedSpriteRecord {
    pub entity: Entity,
    pub mesh_sprite_id: Option<AssetId>,
    pub sprite_handle: Handle<Sprite>,
    pub atlas_id: AssetId,
    pub atlas_index: u32,
    #[cfg(feature = "lighting-2d")]
    pub normal_index: u32,
    pub alpha_mode: SpriteAlphaEncoding,
    pub filter_override: SpriteFilterMode,
    pub effective_filter: FilterMode,
    pub mask_interaction: SpriteMaskInteraction,
    pub layer_mask: u32,
    pub sort_layer: SortLayer,
    pub sort_order: SortOrder,
    pub sort_mode: u32,
    pub sort_pos: Vec2,
    pub translucent: bool,
    pub sorting_group: Option<(u32, u32)>,
    pub visible: bool,
    pub atlas_ready: bool,
    pub bounds_affine: ([f32; 3], [f32; 3]),
    pub bounds_pivot: Vec2,
    pub instance: SpriteInstance,
}

/// View-culled, sort-ordered masked sprite ready to interleave inside the 2D
/// sprite pass.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PreparedMaskedSpriteDraw {
    pub boundary_key: [u32; 4],
    pub entity_tie: (u32, u32),
    pub sub_order: u32,
    pub mesh_sprite_id: Option<AssetId>,
    pub atlas_index: u32,
    #[cfg(feature = "lighting-2d")]
    pub normal_index: u32,
    pub alpha_mode: SpriteAlphaEncoding,
    pub filter_mode: FilterMode,
    pub mask_interaction: SpriteMaskInteraction,
    pub instance: SpriteInstance,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_masked_sprite_record(
    entity: Entity,
    slot_cursor: u32,
    sprite_handle: Handle<Sprite>,
    is_polygon_mesh: bool,
    patch: Option<SpritePatch>,
    renderer: &SpriteRenderer,
    transform: &WorldTransform2D,
    parallax: Vec2,
    layer_mask: u32,
    sort_mode: u32,
    group: Option<GroupedSlotAssignment>,
    sprite: &Sprite,
    atlas: &TextureAtlas,
    atlas_id: AssetId,
    atlas_index: u32,
    atlas_ready: bool,
    normal_index: u32,
) -> MaskedSpriteRecord {
    let (eff_layer, eff_order, eff_sort_mode, eff_sort_pos, eff_translucent, sorting_group) = match group {
        Some(g) => (
            g.root_group.sort_layer,
            g.root_group.sort_order,
            g.root_sort_mode,
            g.root_sort_pos,
            true,
            Some((
                g.group_rank,
                g.base_intra_rank.saturating_add(slot_cursor).min(u32::MAX - 1),
            )),
        ),
        None => (
            renderer.sort_layer,
            renderer.sort_order,
            sort_mode,
            transform.position().to_glam(),
            renderer.color.a() < 1.0 - f32::EPSILON,
            None,
        ),
    };
    let effective_position = transform.position().to_glam() + parallax;
    let pivot = effective_pivot(renderer, sprite);
    let (r0, r1, region_uv, bounds_pivot, pivot_packed, flags_atlas) = if is_polygon_mesh {
        let (scale_eff, pivot_eff) =
            polygon_flip_transform(transform.scale().to_glam(), pivot, renderer.flip_x(), renderer.flip_y());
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
        (
            r0,
            r1,
            region_uv,
            pivot_eff,
            [quantize_unorm16(pivot_eff.x), quantize_unorm16(pivot_eff.y)],
            pack_flags_atlas_with_layer(false, false, atlas_index, eff_layer.index()),
        )
    } else if let Some(patch) = patch {
        let (r0, r1) = compose_patch_affine(
            effective_position,
            transform.rotation(),
            transform.scale().to_glam(),
            renderer.size().to_glam(),
            pivot,
            patch.local_min,
            patch.local_max,
        );
        let region_uv = pack_region_uv(patch.uv_min.x, patch.uv_min.y, patch.uv_max.x, patch.uv_max.y);
        (
            r0,
            r1,
            region_uv,
            Vec2::ZERO,
            [0, 0],
            pack_flags_atlas_with_layer(renderer.flip_x(), renderer.flip_y(), atlas_index, eff_layer.index()),
        )
    } else {
        let (r0, r1) = compose_affine(
            effective_position,
            transform.rotation(),
            transform.scale().to_glam(),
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
        (
            r0,
            r1,
            region_uv,
            pivot,
            [quantize_unorm16(pivot.x), quantize_unorm16(pivot.y)],
            pack_flags_atlas_with_layer(renderer.flip_x(), renderer.flip_y(), atlas_index, eff_layer.index()),
        )
    };

    let instance = SpriteInstance {
        affine2_row0: r0,
        affine2_row1: r1,
        region_uv,
        pivot: pivot_packed,
        color: quantize_color([
            renderer.color.r(),
            renderer.color.g(),
            renderer.color.b(),
            renderer.color.a(),
        ]),
        flags_atlas,
        fill: quantize_color([
            renderer.fill.r(),
            renderer.fill.g(),
            renderer.fill.b(),
            renderer.fill.a(),
        ]),
    };

    #[cfg(not(feature = "lighting-2d"))]
    let _ = normal_index;
    MaskedSpriteRecord {
        entity,
        mesh_sprite_id: is_polygon_mesh.then_some(sprite_handle.id()),
        sprite_handle,
        atlas_id,
        atlas_index,
        #[cfg(feature = "lighting-2d")]
        normal_index,
        alpha_mode: atlas.alpha_mode,
        filter_override: renderer.filter_mode(),
        effective_filter: effective_filter_mode(renderer, atlas),
        mask_interaction: renderer.mask_interaction(),
        layer_mask,
        sort_layer: eff_layer,
        sort_order: eff_order,
        sort_mode: eff_sort_mode,
        sort_pos: eff_sort_pos,
        translucent: eff_translucent,
        sorting_group,
        visible: renderer.is_visible(),
        atlas_ready,
        bounds_affine: (r0, r1),
        bounds_pivot,
        instance,
    }
}

/// Filter and sort persistent masked sprite records against `params` using the
/// exact same 4-word sort key as `sprite_cull.wgsl`.
pub(crate) fn cull_and_sort_masked_records<'a>(
    records: impl Iterator<Item = &'a Vec<MaskedSpriteRecord>>,
    params: &SpriteCullParams,
) -> Vec<PreparedMaskedSpriteDraw> {
    let viewport = acacia_core::engine::rect_between(
        Vec2::new(params.viewport_min_x, params.viewport_min_y),
        Vec2::new(params.viewport_max_x, params.viewport_max_y),
    );
    let mut out = Vec::new();
    for entity_copies in records {
        for (sub_idx, rec) in entity_copies.iter().enumerate() {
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
            let boundary_key = match rec.sorting_group {
                Some((group_rank, intra_rank)) => {
                    let depth_bits = sort_depth_bits(depth);
                    let w0 = (u32::from(rec.sort_layer.index()) << 24)
                        | (u32::from(acacia_render::sort_key::bias_order(rec.sort_order)) << 8)
                        | (depth_bits >> 24);
                    let w1 = ((depth_bits & 0x00FF_FFFF) << 8) | SORTING_GROUP_W1_TAG;
                    [w0, w1, group_rank, intra_rank]
                }
                None => {
                    let sort_key = acacia_render::sort_key::encode(
                        rec.sort_layer,
                        rec.translucent,
                        rec.sort_order,
                        depth,
                        rec.atlas_index,
                        0,
                    );
                    encode_slice_boundary_key(sort_key)
                }
            };
            out.push(PreparedMaskedSpriteDraw {
                boundary_key,
                entity_tie: (rec.entity.generation().min(0x7FFF), rec.entity.index()),
                sub_order: sub_idx as u32,
                mesh_sprite_id: rec.mesh_sprite_id,
                atlas_index: rec.atlas_index,
                #[cfg(feature = "lighting-2d")]
                normal_index: rec.normal_index,
                alpha_mode: rec.alpha_mode,
                filter_mode: rec.effective_filter,
                mask_interaction: rec.mask_interaction,
                instance: rec.instance,
            });
        }
    }
    out.sort_unstable_by_key(|d| (d.boundary_key, d.entity_tie, d.sub_order));
    out
}
