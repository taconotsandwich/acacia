//! On-demand CPU sprite inspection (`collect_sprites`) and the single
//! extensible 2D painter-ordered render pass (`AcaciaSpritesFeature`).
//!
//! Runtime rendering culls, compacts, sorts, and packs sprites on the GPU
//! from the persistent [`crate::gpu_table::SpriteGpuTable`] via
//! [`crate::gpu_cull::SpriteGpuCuller`]. [`collect_sprites`] remains as an
//! on-demand CPU reader for editor stats, picking tests, and GPU readback
//! reference comparisons.

use acacia_core::engine::EntityBits;
use acacia_core::engine::ToGlam;
mod contributor;
pub(crate) mod cull_pass;
pub mod feature;
pub(crate) mod motion;
pub(crate) mod sprite_batch;
#[cfg(feature = "lighting-2d")]
pub(crate) mod world_lighting;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use acacia_core::{AssetId, Entity, FilterMode, Frustum, Rect, Vector2};
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_ecs::world::World;
use acacia_ecs::{Active, RenderLayers};
use acacia_gpu::GpuTextureId;
use acacia_loader::{AssetServer, Handle};
use acacia_render::CullingParams;
use glam::{Vec2, Vec3};

use crate::atlas_index::SpriteAtlasIndex;
use crate::atlas_upload::SpriteAtlasTextures;
use crate::camera_selection::{Render2DView, active_render_camera_2d};
use crate::camera2d::{Render2DSettings, camera_2d_target_size, viewport_rect};
use crate::effective_sprite::{resolve_effective_sprite, snapshot_into};
use crate::instance::{
    INSTANCE_ATLAS_MASK, SpriteInstance, pack_flags_atlas_with_layer, pack_region_uv, quantize_color, quantize_unorm16,
};
use crate::parallax::ParallaxOffset;
use crate::renderer::{SpriteDrawMode, SpriteRenderer};
use crate::sort::{IsometricProjection, sprite_sort_key};
use crate::sorting_group::{
    IntraLevelKey, SortingGroupIndex, active_sorting_group_chain, intra_group_key, sprite_level,
    world_has_sorting_groups,
};
use crate::sprite_asset::{Sprite, TextureAtlas};
use crate::sprite_patches::{
    SpritePatch, build_sprite_patches, compose_patch_affine, effective_filter_mode, effective_sprite_size_world,
};

pub use contributor::{
    CollectRenderDraws2D, PrepareRenderDraws2D, RenderDraw2D, RenderDrawContributor2D, RenderDrawRegistry2D,
    RenderPassTarget2D, SubmitRenderDraw2D,
};

/// One sprite ready for CPU inspection or reference comparison.
#[derive(Debug, Clone)]
pub struct CollectedSprite {
    /// Renderable identity for the current view's motion history.
    pub entity: Entity,
    /// Sort key (see `acacia_render::sort_key`).
    pub sort_key: u128,
    /// The GPU-ready instance struct.
    pub instance: SpriteInstance,
    /// AssetId of the atlas this sprite renders against.
    pub atlas_asset: AssetId,
    /// GPU texture handle for the atlas.
    pub atlas_texture: Option<acacia_gpu::GpuTextureId>,
    /// Alpha mode baked into the atlas at import time.
    pub atlas_alpha_mode: crate::sprite_asset::SpriteAlphaEncoding,
    /// Sampler filter mode configured on the atlas.
    pub atlas_filter_mode: FilterMode,
    /// Asset-layer handle to this sprite's optional companion normal map.
    pub normal_map: Option<acacia_loader::Handle<acacia_image::Texture>>,
    /// Resolved GPU normal-map texture for this sprite, when resolved.
    pub normal_texture: Option<GpuTextureId>,
}

/// Collect output: sprites sorted ascending by `sort_key`, plus the sorted
/// `AssetId(atlas)` list for visible sprites.
#[derive(Debug, Clone, Default)]
pub struct CollectedFrame {
    pub sprites: Vec<CollectedSprite>,
    pub atlases: Vec<AssetId>,
}

/// Collect all visible sprites from the world for the active `Camera2D` into a
/// sorted list for on-demand CPU inspection (editor stats, picking, and test
/// reference oracles). Production rendering culls and sorts on the GPU.
pub fn collect_sprites(world: &World) -> CollectedFrame {
    let view = active_render_camera_2d(world).map(Render2DView::Camera2D);
    collect_sprites_for_view(world, view.as_ref())
}

pub(crate) fn resolve_sprite_asset(handle: &Handle<Sprite>, server: Option<&AssetServer>) -> Option<Arc<Sprite>> {
    if let Some(sprite) = handle.get() {
        return Some(sprite);
    }
    let server = server?;
    let canonical = server.get_handle::<Sprite>(handle.id()).or_else(|| {
        server
            .has_catalog_entry(handle.id())
            .then(|| server.load::<Sprite>(handle.id()))
    })?;
    canonical.get()
}

pub(crate) fn resolve_atlas_asset(
    handle: &Handle<TextureAtlas>,
    server: Option<&AssetServer>,
) -> Option<Arc<TextureAtlas>> {
    if let Some(atlas) = handle.get() {
        return Some(atlas);
    }
    let server = server?;
    let canonical = server.get_handle::<TextureAtlas>(handle.id()).or_else(|| {
        server
            .has_catalog_entry(handle.id())
            .then(|| server.load::<TextureAtlas>(handle.id()))
    })?;
    canonical.get()
}

/// Perform 2D frustum and render-layer visibility culling against `world` for
/// script [`CullingParams`].
pub fn cull_2d_entities(world: &World, params: &CullingParams) -> Vec<Entity> {
    let culling_mask = params.culling_mask().value();
    if culling_mask == 0 || !params.view_matrix().is_finite() || !params.projection_matrix().is_finite() {
        return Vec::new();
    }
    let frustum = Frustum::from_view_proj(params.view_matrix() * params.projection_matrix());
    let any_previous = acacia_ecs::engine::has_any_previous_pose_2d(world);
    let alpha = if any_previous {
        acacia_ecs::engine::world_interpolation_alpha(world)
    } else {
        1.0
    };
    let mut sprite_overrides = Vec::new();
    snapshot_into(world, &mut sprite_overrides);
    let asset_server = world.get_resource::<AssetServer>();

    let mut visible = Vec::new();
    world.query_each::<(
        Entity,
        &SpriteRenderer,
        &WorldTransform2D,
        Option<&ParallaxOffset>,
        Option<&RenderLayers>,
    ), Active, ()>(|(entity, renderer, transform, parallax, layers)| {
        if !renderer.is_visible() {
            return;
        }
        let entity_layers = layers.copied().unwrap_or_default();
        if !entity_layers.intersects(culling_mask) {
            return;
        }
        let sprite_handle =
            resolve_effective_sprite(&sprite_overrides, world, entity).unwrap_or_else(|| renderer.sprite.clone());
        let Some(sprite) = resolve_sprite_asset(&sprite_handle, asset_server.as_deref()) else {
            return;
        };
        let visual = if any_previous {
            acacia_ecs::engine::visual_world_transform_2d(world, entity, transform, alpha)
        } else {
            *transform
        };
        let size_world = effective_sprite_size_world(renderer, &sprite);
        if size_world.x <= 0.0 || size_world.y <= 0.0 {
            return;
        }
        let pivot = effective_pivot(renderer, &sprite);
        let parallax_val = parallax.copied().unwrap_or_default();
        let mut any_copy_visible = false;
        parallax_val.for_each_copy_offset(|_, copy_offset| {
            if any_copy_visible {
                return;
            }
            let effective_position = visual.position().to_glam() + copy_offset;
            let affine = compose_affine(
                effective_position,
                visual.rotation(),
                visual.scale().to_glam(),
                size_world,
            );
            let bounds = quad_bounds(affine, pivot);
            let aabb = acacia_core::engine::aabb3d(
                Vec3::new(bounds.min().x, bounds.min().y, 0.0),
                Vec3::new(bounds.max().x, bounds.max().y, 0.0),
            );
            if frustum.intersects_aabb(&aabb) {
                any_copy_visible = true;
            }
        });
        if any_copy_visible {
            visible.push(entity);
        }
    });
    visible
}

pub(crate) fn collect_sprites_for_view(world: &World, view: Option<&Render2DView>) -> CollectedFrame {
    let mut output = CollectedFrame::default();
    let Some(view) = view else {
        return output;
    };

    let mut sprite_overrides = Vec::new();
    snapshot_into(world, &mut sprite_overrides);
    let any_previous = acacia_ecs::engine::has_any_previous_pose_2d(world);
    let alpha = if any_previous {
        acacia_ecs::engine::world_interpolation_alpha(world)
    } else {
        1.0
    };
    let settings = Render2DSettings::from_world(world);
    let atlas_textures = world.get_resource::<SpriteAtlasTextures>();
    let asset_server = world.get_resource::<AssetServer>();

    let (culling_mask, viewport) = match view {
        Render2DView::Camera2D(camera) => {
            let screen = camera_2d_target_size(world, &camera.camera);
            let viewport = viewport_rect(
                &camera.camera,
                camera.transform.position().to_glam(),
                &screen,
                &settings,
            );
            (camera.camera.culling_mask, Some(viewport))
        }
        Render2DView::World3D { culling_mask, .. } => (*culling_mask, None),
    };

    let mut atlas_seen = HashSet::new();
    let mut visible_copies: Vec<(Entity, usize, Vec2, Handle<Sprite>)> = Vec::new();
    world.query_each::<(
        Entity,
        &SpriteRenderer,
        &WorldTransform2D,
        Option<&ParallaxOffset>,
        Option<&RenderLayers>,
    ), Active, ()>(|(entity, renderer, transform, parallax, layers)| {
        if !renderer.is_visible() {
            return;
        }
        let layers = layers.copied().unwrap_or_default();
        if !layers.intersects(culling_mask) {
            return;
        }
        let sprite_handle =
            resolve_effective_sprite(&sprite_overrides, world, entity).unwrap_or_else(|| renderer.sprite.clone());
        let Some(sprite) = resolve_sprite_asset(&sprite_handle, asset_server.as_deref()) else {
            return;
        };
        let Some(_atlas) = resolve_atlas_asset(&sprite.atlas, asset_server.as_deref()) else {
            return;
        };
        let visual = if any_previous {
            acacia_ecs::engine::visual_world_transform_2d(world, entity, transform, alpha)
        } else {
            *transform
        };
        let size_world = effective_sprite_size_world(renderer, &sprite);
        if size_world.x <= 0.0 || size_world.y <= 0.0 {
            return;
        }
        let pivot = effective_pivot(renderer, &sprite);
        let parallax_val = parallax.copied().unwrap_or_default();
        let mut pushed_any = false;
        parallax_val.for_each_copy_offset(|copy_idx, copy_offset| {
            let effective_position = visual.position().to_glam() + copy_offset;
            if let Some(viewport) = viewport {
                let affine = compose_affine(
                    effective_position,
                    visual.rotation(),
                    visual.scale().to_glam(),
                    size_world,
                );
                if !quad_bounds(affine, pivot).intersects_open(viewport) {
                    return;
                }
            }
            visible_copies.push((entity, copy_idx, copy_offset, sprite_handle.clone()));
            pushed_any = true;
        });
        if pushed_any {
            let atlas_id = sprite.atlas.id();
            if atlas_seen.insert(atlas_id) {
                output.atlases.push(atlas_id);
            }
        }
    });

    output.atlases.sort_by_key(|id| id.value());
    let mut atlas_index_by_id: HashMap<AssetId, u32> = HashMap::with_capacity(output.atlases.len());
    if let Some(registry) = world.get_resource::<SpriteAtlasIndex>()
        && output.atlases.iter().all(|id| registry.index_of(*id).is_some())
    {
        for &id in &output.atlases {
            if let Some(idx) = registry.index_of(id) {
                atlas_index_by_id.insert(id, idx);
            }
        }
    } else {
        for (i, id) in output.atlases.iter().enumerate() {
            atlas_index_by_id.insert(*id, (i as u32).min(INSTANCE_ATLAS_MASK));
        }
    }

    let has_groups = world_has_sorting_groups(world);
    let group_index = if has_groups {
        Some(SortingGroupIndex::build(world, any_previous, alpha))
    } else {
        None
    };
    let iso_axis = if has_groups {
        world
            .get_resource::<IsometricProjection>()
            .map(|proj| proj.axis)
            .unwrap_or(Vec2::ONE)
    } else {
        Vec2::ONE
    };

    struct CollectedSpriteEntry {
        outer_words: [u32; 4],
        intra_levels: Vec<IntraLevelKey>,
        entity: Entity,
        copy_idx: usize,
        patch_idx: usize,
        sprite: CollectedSprite,
    }
    let mut sprites_with_entity: Vec<CollectedSpriteEntry> = Vec::with_capacity(visible_copies.len());
    let mut patches = Vec::new();
    for (entity, copy_idx, copy_offset, effective_sprite) in visible_copies {
        let Some(row) = world.query_one::<(&SpriteRenderer, &WorldTransform2D), Active, ()>(entity) else {
            continue;
        };
        let (renderer, transform) = row.get();
        let Some(sprite) = resolve_sprite_asset(&effective_sprite, asset_server.as_deref()) else {
            continue;
        };
        let Some(atlas) = resolve_atlas_asset(&sprite.atlas, asset_server.as_deref()) else {
            continue;
        };
        let visual = if any_previous {
            acacia_ecs::engine::visual_world_transform_2d(world, entity, transform, alpha)
        } else {
            *transform
        };
        let effective_position = visual.position().to_glam() + copy_offset;
        let atlas_index = *atlas_index_by_id.get(&sprite.atlas.id()).unwrap_or(&0);
        let (outer_words, intra_levels, sort_key) = if let Some(ref index) = group_index
            && !index.is_empty()
            && let chain = active_sorting_group_chain(world, entity)
            && let Some(&(root_entity, _)) = chain.first()
            && let Some(root) = index.get_root(root_entity)
        {
            let words = root.boundary_words(iso_axis, 0);
            let levels = intra_group_key(
                world,
                &chain,
                sprite_level(world, entity, renderer, visual.position().to_glam(), iso_axis),
                iso_axis,
                any_previous.then_some(alpha),
            );
            let key = (u128::from(words[0]) << 64) | (u128::from(words[1]) << 32) | u128::from(root.group_rank);
            (words, levels, key)
        } else {
            let key = sprite_sort_key(
                world,
                entity,
                renderer,
                visual.position().to_glam(),
                &atlas,
                atlas_index,
            );
            let words = [
                ((key >> 64) & 0xFFFF_FFFF) as u32,
                ((key >> 32) & 0xFFFF_FFFF) as u32,
                ((((key >> 15) & 0x1_FFFF) as u32) << 15) | entity.generation().min(0x7FFF),
                entity.index(),
            ];
            (words, Vec::new(), key)
        };
        let atlas_texture = atlas
            .gpu_texture
            .or_else(|| atlas_textures.as_ref().and_then(|cache| cache.get(sprite.atlas.id())));
        let filter_mode = effective_filter_mode(renderer, &atlas);
        let eff_layer = (outer_words[0] >> 24) as u8;

        if renderer.draw_mode() == SpriteDrawMode::Simple {
            let instance = build_instance(
                renderer,
                effective_position,
                visual.rotation(),
                visual.scale().to_glam(),
                &sprite,
                &atlas,
                atlas_index,
                eff_layer,
            );
            sprites_with_entity.push(CollectedSpriteEntry {
                outer_words,
                intra_levels,
                entity,
                copy_idx,
                patch_idx: 0,
                sprite: CollectedSprite {
                    entity,
                    sort_key,
                    instance,
                    atlas_asset: sprite.atlas.id(),
                    atlas_texture,
                    atlas_alpha_mode: atlas.alpha_mode,
                    atlas_filter_mode: filter_mode,
                    normal_map: sprite.normal_map.clone(),
                    normal_texture: None,
                },
            });
        } else {
            build_sprite_patches(
                &sprite,
                &atlas,
                renderer.draw_mode(),
                renderer.size().to_glam(),
                renderer.flip_x(),
                renderer.flip_y(),
                &mut patches,
            );
            for (patch_idx, &patch) in patches.iter().enumerate() {
                let instance = build_patch_instance(
                    renderer,
                    effective_position,
                    visual.rotation(),
                    visual.scale().to_glam(),
                    &sprite,
                    patch,
                    atlas_index,
                    eff_layer,
                );
                if let Some(viewport) = viewport
                    && !quad_bounds((instance.affine2_row0, instance.affine2_row1), Vec2::ZERO)
                        .intersects_open(viewport)
                {
                    continue;
                }
                sprites_with_entity.push(CollectedSpriteEntry {
                    outer_words,
                    intra_levels: intra_levels.clone(),
                    entity,
                    copy_idx,
                    patch_idx,
                    sprite: CollectedSprite {
                        entity,
                        sort_key,
                        instance,
                        atlas_asset: sprite.atlas.id(),
                        atlas_texture,
                        atlas_alpha_mode: atlas.alpha_mode,
                        atlas_filter_mode: filter_mode,
                        normal_map: sprite.normal_map.clone(),
                        normal_texture: None,
                    },
                });
            }
        }
    }

    sprites_with_entity.sort_unstable_by(|a, b| {
        a.outer_words
            .cmp(&b.outer_words)
            .then_with(|| a.intra_levels.cmp(&b.intra_levels))
            .then_with(|| a.entity.cmp(&b.entity))
            .then_with(|| a.copy_idx.cmp(&b.copy_idx))
            .then_with(|| a.patch_idx.cmp(&b.patch_idx))
    });
    output
        .sprites
        .extend(sprites_with_entity.into_iter().map(|entry| entry.sprite));
    output
}

/// Build a `SpriteInstance` for one sub-quad patch of a `Sliced` or `Tiled` sprite.
#[allow(clippy::too_many_arguments)]
fn build_patch_instance(
    renderer: &SpriteRenderer,
    position: Vec2,
    rotation: f32,
    scale: Vec2,
    sprite: &Sprite,
    patch: SpritePatch,
    atlas_index: u32,
    sort_layer: u8,
) -> SpriteInstance {
    let pivot = effective_pivot(renderer, sprite);
    let (affine_row0, affine_row1) = compose_patch_affine(
        position,
        rotation,
        scale,
        renderer.size().to_glam(),
        pivot,
        patch.local_min,
        patch.local_max,
    );
    SpriteInstance {
        affine2_row0: affine_row0,
        affine2_row1: affine_row1,
        region_uv: pack_region_uv(patch.uv_min.x, patch.uv_min.y, patch.uv_max.x, patch.uv_max.y),
        pivot: [0, 0],
        color: quantize_color([
            renderer.color.r(),
            renderer.color.g(),
            renderer.color.b(),
            renderer.color.a(),
        ]),
        flags_atlas: pack_flags_atlas_with_layer(renderer.flip_x(), renderer.flip_y(), atlas_index, sort_layer),
        fill: quantize_color([
            renderer.fill.r(),
            renderer.fill.g(),
            renderer.fill.b(),
            renderer.fill.a(),
        ]),
    }
}

/// Build a `SpriteInstance` from a renderer, transform, sprite and atlas.
#[allow(clippy::too_many_arguments)]
fn build_instance(
    renderer: &SpriteRenderer,
    position: Vec2,
    rotation: f32,
    scale: Vec2,
    sprite: &Sprite,
    atlas: &TextureAtlas,
    atlas_index: u32,
    sort_layer: u8,
) -> SpriteInstance {
    let pivot = effective_pivot(renderer, sprite);
    let (affine_row0, affine_row1) = compose_affine(position, rotation, scale, sprite_size_world(sprite));
    let aw = atlas.width.max(1) as f32;
    let ah = atlas.height.max(1) as f32;
    let u0 = sprite.rect.min().x / aw;
    let v0 = sprite.rect.min().y / ah;
    let u1 = sprite.rect.max().x / aw;
    let v1 = sprite.rect.max().y / ah;

    SpriteInstance {
        affine2_row0: affine_row0,
        affine2_row1: affine_row1,
        region_uv: pack_region_uv(u0, v0, u1, v1),
        pivot: [quantize_unorm16(pivot.x), quantize_unorm16(pivot.y)],
        color: quantize_color([
            renderer.color.r(),
            renderer.color.g(),
            renderer.color.b(),
            renderer.color.a(),
        ]),
        flags_atlas: pack_flags_atlas_with_layer(renderer.flip_x(), renderer.flip_y(), atlas_index, sort_layer),
        fill: quantize_color([
            renderer.fill.r(),
            renderer.fill.g(),
            renderer.fill.b(),
            renderer.fill.a(),
        ]),
    }
}

/// The pivot a sprite draws around: the asset's when the renderer uses it,
/// otherwise the renderer's override, clamped to the unit square the
/// instance stores it in.
pub(crate) fn effective_pivot(renderer: &SpriteRenderer, sprite: &Sprite) -> Vec2 {
    let pivot = if renderer.flags.get(crate::renderer::FLAG_USE_ASSET_PIVOT) {
        sprite.pivot
    } else {
        renderer.pivot
    };
    pivot.clamp(Vector2::ZERO, Vector2::ONE).to_glam()
}

/// A sprite's size in world units: its rect's pixels over its pixels per
/// unit.
pub(crate) fn sprite_size_world(sprite: &Sprite) -> Vec2 {
    let ppu = sprite.pixels_per_unit.max(f32::EPSILON);
    Vec2::new(sprite.rect.width() / ppu, sprite.rect.height() / ppu)
}

/// The world-space box around the quad the shader draws: each corner of
/// `[0, 1]²` placed at `affine * (corner - pivot)`.
pub(crate) fn quad_bounds((row0, row1): ([f32; 3], [f32; 3]), pivot: Vec2) -> Rect {
    let corners = [Vec2::ZERO, Vec2::X, Vec2::Y, Vec2::ONE].map(|corner| {
        let local = corner - pivot;
        Vec2::new(
            row0[0] * local.x + row0[1] * local.y + row0[2],
            row1[0] * local.x + row1[1] * local.y + row1[2],
        )
    });
    acacia_core::engine::rect_between(
        corners.into_iter().fold(Vec2::INFINITY, Vec2::min),
        corners.into_iter().fold(Vec2::NEG_INFINITY, Vec2::max),
    )
}

/// Compose the 2×3 row-major affine `T(position) * R(rotation) * S(scale *
/// sprite_size_world)` used by the shader.
pub(crate) fn compose_affine(
    position: Vec2,
    rotation: f32,
    scale: Vec2,
    sprite_size_world: Vec2,
) -> ([f32; 3], [f32; 3]) {
    let cos_r = rotation.cos();
    let sin_r = rotation.sin();
    let sx = scale.x * sprite_size_world.x;
    let sy = scale.y * sprite_size_world.y;
    let row0 = [cos_r * sx, -sin_r * sy, position.x];
    let row1 = [sin_r * sx, cos_r * sy, position.y];
    (row0, row1)
}

/// Graph-resource name the lit sprite pass writes its second (normal) color
/// attachment under. Consumed by `acacia-light2d`'s render feature.
pub const SPRITE_COLOR_TARGET: &str = "sprite_color";
pub const SPRITE_NORMAL_TARGET: &str = "sprite_normal";

#[cfg(test)]
#[path = "tests/render_feature/mod.rs"]
mod tests;
