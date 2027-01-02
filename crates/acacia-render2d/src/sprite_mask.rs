//! [`SpriteMask`], [`SpriteMaskInteraction`], [`SpriteMaskError`], and
//! stencil-mask draw collection for the 2D painter pass.

use acacia_app::{SortLayer, SortOrder};
use acacia_core::engine::ToGlam;
use acacia_core::{AssetId, AssetRef, ComponentTypeId, Entity, FilterMode, Vector2};
use acacia_ecs::engine::{has_any_previous_pose_2d, visual_world_transform_2d, world_interpolation_alpha};
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_ecs::{Active, Component, RenderLayers, World};
use acacia_gpu::GpuTextureId;
use acacia_loader::{AssetServer, Handle};
use acacia_render::sort_key::bias_order;
use glam::Vec2;

use crate::atlas_index::SpriteAtlasIndex;
use crate::atlas_upload::SpriteAtlasTextures;
use crate::gpu_table::{SpriteCullParams, encode_slice_boundary_key};
use crate::instance::{SpriteInstance, pack_flags_atlas, pack_region_uv, quantize_unorm16};
use crate::polygon_mesh::valid_sprite_mesh;
use crate::render_feature::{
    compose_affine, quad_bounds, resolve_atlas_asset, resolve_sprite_asset, sprite_size_world,
};
use crate::sorting_group::SortingGroupIndex;
use crate::sprite_asset::Sprite;

/// How a 2D renderer interacts with active [`SpriteMask`] stencil regions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
#[non_exhaustive]
pub enum SpriteMaskInteraction {
    /// Ignore sprite masks (draw unconditionally).
    #[default]
    None = 0,
    /// Draw only where at least one active [`SpriteMask`] covers the pixel.
    VisibleInsideMask = 1,
    /// Draw only where no active [`SpriteMask`] covers the pixel.
    VisibleOutsideMask = 2,
}

impl SpriteMaskInteraction {
    /// Stable serialized name of this mask interaction.
    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::VisibleInsideMask => "VisibleInsideMask",
            Self::VisibleOutsideMask => "VisibleOutsideMask",
        }
    }

    /// Parse a mask interaction from its canonical name.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "None" => Some(Self::None),
            "VisibleInsideMask" => Some(Self::VisibleInsideMask),
            "VisibleOutsideMask" => Some(Self::VisibleOutsideMask),
            _ => None,
        }
    }

    #[inline]
    pub(crate) const fn from_raw(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::None),
            1 => Some(Self::VisibleInsideMask),
            2 => Some(Self::VisibleOutsideMask),
            _ => None,
        }
    }

    #[inline]
    pub(crate) const fn to_raw(self) -> u8 {
        self as u8
    }
}

/// Validation failure when configuring a [`SpriteMask`].
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum SpriteMaskError {
    /// `alpha_cutoff` is non-finite or outside `0.0..=1.0`.
    #[error("sprite mask alpha cutoff must be finite and within 0.0..=1.0")]
    AlphaCutoffOutOfRange,
}

/// 2D stencil mask writing its [`Sprite`] silhouette into the hardware stencil
/// buffer to reveal or hide renderers with [`SpriteMaskInteraction`].
///
/// While an active `SpriteMask` is visible in the view, world-space text and
/// world-space UI render on top after the sprite stencil pass rather than
/// interleaved.
#[derive(Debug, Clone, Component)]
#[component(enableable)]
pub struct SpriteMask {
    pub(crate) sprite: Handle<Sprite>,
    pub(crate) alpha_cutoff: f32,
    pub(crate) is_custom_range_active: bool,
    pub(crate) front_sort_layer: SortLayer,
    pub(crate) front_sort_order: SortOrder,
    pub(crate) back_sort_layer: SortLayer,
    pub(crate) back_sort_order: SortOrder,
}

impl Default for SpriteMask {
    fn default() -> Self {
        Self::new(AssetRef::nil())
    }
}

impl SpriteMask {
    /// Create a sprite mask for `sprite` with `alpha_cutoff = 0.5` and custom
    /// range disabled.
    pub fn new(sprite: AssetRef<Sprite>) -> Self {
        Self::from_handle(Handle::new(sprite.id()))
    }

    pub(crate) fn from_handle(sprite: Handle<Sprite>) -> Self {
        Self {
            sprite,
            alpha_cutoff: 0.5,
            is_custom_range_active: false,
            front_sort_layer: SortLayer::new(0),
            front_sort_order: SortOrder::new(0),
            back_sort_layer: SortLayer::new(0),
            back_sort_order: SortOrder::new(0),
        }
    }

    pub fn sprite(&self) -> AssetRef<Sprite> {
        AssetRef::new(self.sprite.id())
    }

    pub fn set_sprite(&mut self, sprite: AssetRef<Sprite>) {
        if self.sprite.id() != sprite.id() {
            self.sprite = Handle::new(sprite.id());
        }
    }

    pub fn with_sprite(mut self, sprite: AssetRef<Sprite>) -> Self {
        self.set_sprite(sprite);
        self
    }

    #[inline]
    pub const fn alpha_cutoff(&self) -> f32 {
        self.alpha_cutoff
    }

    pub fn set_alpha_cutoff(&mut self, cutoff: f32) -> Result<(), SpriteMaskError> {
        let valid = crate::engine::check_set_alpha_cutoff(self, cutoff)?;
        crate::engine::apply_set_alpha_cutoff(self, valid);
        Ok(())
    }

    pub fn with_alpha_cutoff(mut self, cutoff: f32) -> Result<Self, SpriteMaskError> {
        self.set_alpha_cutoff(cutoff)?;
        Ok(self)
    }

    #[inline]
    pub const fn is_custom_range_active(&self) -> bool {
        self.is_custom_range_active
    }

    pub fn set_is_custom_range_active(&mut self, active: bool) {
        self.is_custom_range_active = active;
    }

    #[inline]
    pub const fn with_is_custom_range_active(mut self, active: bool) -> Self {
        self.is_custom_range_active = active;
        self
    }

    #[inline]
    pub const fn front_sort_layer(&self) -> SortLayer {
        self.front_sort_layer
    }

    pub fn set_front_sort_layer(&mut self, layer: SortLayer) {
        self.front_sort_layer = layer;
    }

    #[inline]
    pub const fn with_front_sort_layer(mut self, layer: SortLayer) -> Self {
        self.front_sort_layer = layer;
        self
    }

    #[inline]
    pub const fn front_sort_order(&self) -> SortOrder {
        self.front_sort_order
    }

    pub fn set_front_sort_order(&mut self, order: SortOrder) {
        self.front_sort_order = order;
    }

    #[inline]
    pub const fn with_front_sort_order(mut self, order: SortOrder) -> Self {
        self.front_sort_order = order;
        self
    }

    #[inline]
    pub const fn back_sort_layer(&self) -> SortLayer {
        self.back_sort_layer
    }

    pub fn set_back_sort_layer(&mut self, layer: SortLayer) {
        self.back_sort_layer = layer;
    }

    #[inline]
    pub const fn with_back_sort_layer(mut self, layer: SortLayer) -> Self {
        self.back_sort_layer = layer;
        self
    }

    #[inline]
    pub const fn back_sort_order(&self) -> SortOrder {
        self.back_sort_order
    }

    pub fn set_back_sort_order(&mut self, order: SortOrder) {
        self.back_sort_order = order;
    }

    #[inline]
    pub const fn with_back_sort_order(mut self, order: SortOrder) -> Self {
        self.back_sort_order = order;
        self
    }
}

/// Whether a mask stencil draw increments or decrements the hardware stencil
/// reference count.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum MaskStencilOp {
    Increment,
    Decrement,
}

/// Culled, ready-to-draw [`SpriteMask`] instance for one view.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PreparedSpriteMaskDraw {
    pub mesh_sprite_id: Option<AssetId>,
    pub atlas_index: u32,
    pub filter_mode: FilterMode,
    pub instance: SpriteInstance,
}

/// Scheduled stencil mutation at a specific 4-word painter boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ScheduledMaskOp {
    pub boundary_key: [u32; 4],
    pub mask_index: usize,
    pub op: MaskStencilOp,
}

/// Fast O(archetypes) check: true iff any entity in `world` carries a
/// [`SpriteMask`] component.
#[inline]
pub(crate) fn world_has_sprite_masks(world: &World) -> bool {
    let tid = ComponentTypeId::of::<SpriteMask>();
    world
        .archetypes()
        .tables()
        .any(|table| table.has_component(tid) && !table.is_empty())
}

/// Encode `alpha_cutoff` (`0.0..=1.0`) to 16-bit precision across the red and
/// green channels of `SpriteInstance.color` (`cutoff = tint.r + tint.g / 255.0`).
#[inline]
pub(crate) fn encode_mask_alpha_cutoff(alpha_cutoff: f32) -> [u8; 4] {
    let q = (alpha_cutoff.clamp(0.0, 1.0) * 65025.0).round() as u32;
    [(q / 255) as u8, (q % 255) as u8, 0, 255]
}

/// Compute the inclusive `[Increment, Decrement]` boundary keys for a custom
/// range `(back_layer, back_order) ..= (front_layer, front_order)`. Returns
/// `None` when `back > front` (empty range).
pub(crate) fn mask_custom_range_boundaries(
    back_layer: SortLayer,
    back_order: SortOrder,
    front_layer: SortLayer,
    front_order: SortOrder,
) -> Option<([u32; 4], [u32; 4])> {
    if (back_layer.index(), back_order.value()) > (front_layer.index(), front_order.value()) {
        return None;
    }
    let inc_key = (u128::from(back_layer.index()) << 88) | (u128::from(bias_order(back_order)) << 72);
    let dec_key = (u128::from(front_layer.index()) << 88)
        | (u128::from(bias_order(front_order)) << 72)
        | 0xFF_FFFF_FFFF_FFFF_FFFF;
    Some((encode_slice_boundary_key(inc_key), encode_slice_boundary_key(dec_key)))
}

/// Register atlases referenced by active [`SpriteMask`]s into `atlas_index`
/// during `PreRender` so mask draws always have a valid atlas slot even when
/// no [`crate::SpriteRenderer`] shares that atlas.
pub(crate) fn register_sprite_mask_atlases(world: &World, atlas_index: &mut SpriteAtlasIndex) {
    if !world_has_sprite_masks(world) {
        return;
    }
    let asset_server = world.get_resource::<AssetServer>();
    let atlas_textures = world.get_resource::<SpriteAtlasTextures>();
    world.query_each::<(&SpriteMask, &WorldTransform2D), Active, ()>(|(mask, _)| {
        let Some(sprite) = resolve_sprite_asset(&mask.sprite, asset_server.as_deref()) else {
            return;
        };
        let Some(atlas) = resolve_atlas_asset(&sprite.atlas, asset_server.as_deref()) else {
            return;
        };
        let atlas_id = sprite.atlas.id();
        let atlas_texture = atlas
            .gpu_texture
            .or_else(|| atlas_textures.as_ref().and_then(|cache| cache.get(atlas_id)));
        atlas_index.register(atlas_id, atlas_texture, atlas.alpha_mode, atlas.filter_mode);
    });
}

/// Collect polygon `Sprite` handles referenced by active [`SpriteMask`]s so
/// [`crate::polygon_mesh::SpritePolygonMeshCache`] caches their GPU buffers.
pub(crate) fn collect_mask_polygon_handles(
    world: &World,
    handles: &mut std::collections::HashMap<AssetId, Handle<Sprite>>,
) {
    if !world_has_sprite_masks(world) {
        return;
    }
    let asset_server = world.get_resource::<AssetServer>();
    world.query_each::<(&SpriteMask, &WorldTransform2D), Active, ()>(|(mask, _)| {
        let Some(sprite) = resolve_sprite_asset(&mask.sprite, asset_server.as_deref()) else {
            return;
        };
        if valid_sprite_mesh(&sprite).is_some() {
            handles.entry(mask.sprite.id()).or_insert_with(|| mask.sprite.clone());
        }
    });
}

/// Whether at least one active [`SpriteMask`] intersects `culling_mask` and
/// has a non-empty range and loaded sprite/atlas texture.
pub(crate) fn has_visible_sprite_mask(world: &World, culling_mask: u32) -> bool {
    if culling_mask == 0 || !world_has_sprite_masks(world) {
        return false;
    }
    let asset_server = world.get_resource::<AssetServer>();
    let atlas_textures = world.get_resource::<SpriteAtlasTextures>();
    let mut found = false;
    world.query_each::<(&SpriteMask, &WorldTransform2D, Option<&RenderLayers>), Active, ()>(|(mask, _, layers)| {
        if found {
            return;
        }
        if !layers.copied().unwrap_or_default().intersects(culling_mask) {
            return;
        }
        if mask.is_custom_range_active
            && (mask.back_sort_layer.index(), mask.back_sort_order.value())
                > (mask.front_sort_layer.index(), mask.front_sort_order.value())
        {
            return;
        }
        let Some(sprite) = resolve_sprite_asset(&mask.sprite, asset_server.as_deref()) else {
            return;
        };
        let Some(atlas) = resolve_atlas_asset(&sprite.atlas, asset_server.as_deref()) else {
            return;
        };
        let tex = atlas
            .gpu_texture
            .or_else(|| atlas_textures.as_ref().and_then(|cache| cache.get(sprite.atlas.id())));
        if tex.is_some_and(|t| t != GpuTextureId::PLACEHOLDER) {
            found = true;
        }
    });
    found
}

/// Collect visible [`SpriteMask`] draw instances and their scheduled
/// `Increment` / `Decrement` stencil ops for one `Camera2D` view.
pub(crate) fn collect_visible_sprite_masks(
    world: &World,
    params: &SpriteCullParams,
    atlas_index: &SpriteAtlasIndex,
    group_index: Option<&SortingGroupIndex>,
) -> (Vec<PreparedSpriteMaskDraw>, Vec<ScheduledMaskOp>) {
    if params.culling_mask == 0 || !world_has_sprite_masks(world) {
        return (Vec::new(), Vec::new());
    }
    let asset_server = world.get_resource::<AssetServer>();
    let any_previous = has_any_previous_pose_2d(world);
    let alpha = if any_previous {
        world_interpolation_alpha(world)
    } else {
        1.0
    };
    let viewport = acacia_core::engine::rect_between(
        Vec2::new(params.viewport_min_x, params.viewport_min_y),
        Vec2::new(params.viewport_max_x, params.viewport_max_y),
    );
    let iso_axis = Vec2::new(params.iso_axis_x, params.iso_axis_y);

    let mut draws = Vec::new();
    let mut ops = Vec::new();
    world.query_each::<(Entity, &SpriteMask, &WorldTransform2D, Option<&RenderLayers>), Active, ()>(
        |(entity, mask, transform, layers)| {
            if !layers.copied().unwrap_or_default().intersects(params.culling_mask) {
                return;
            }
            let Some(sprite) = resolve_sprite_asset(&mask.sprite, asset_server.as_deref()) else {
                return;
            };
            let Some(atlas) = resolve_atlas_asset(&sprite.atlas, asset_server.as_deref()) else {
                return;
            };
            let atlas_id = sprite.atlas.id();
            let Some(atlas_idx) = atlas_index.index_of(atlas_id) else {
                return;
            };
            let Some(entry) = atlas_index.entries().get(atlas_idx as usize) else {
                return;
            };
            if entry.texture == GpuTextureId::PLACEHOLDER {
                return;
            }
            let visual = if any_previous {
                visual_world_transform_2d(world, entity, transform, alpha)
            } else {
                *transform
            };
            let size_world = sprite_size_world(&sprite);
            if size_world.x <= 0.0 || size_world.y <= 0.0 {
                return;
            }
            let pivot = sprite.pivot.clamp(Vector2::ZERO, Vector2::ONE);
            let affine = compose_affine(
                visual.position().to_glam(),
                visual.rotation(),
                visual.scale().to_glam(),
                size_world,
            );
            if params.cull_bounds != 0 && !quad_bounds(affine, pivot.to_glam()).intersects_open(viewport) {
                return;
            }

            // Compute mask scoping boundaries before pushing the draw.
            let scope_ops: (Option<[u32; 4]>, Option<[u32; 4]>) = if mask.is_custom_range_active {
                let Some((inc, dec)) = mask_custom_range_boundaries(
                    mask.back_sort_layer,
                    mask.back_sort_order,
                    mask.front_sort_layer,
                    mask.front_sort_order,
                ) else {
                    return;
                };
                (Some(inc), Some(dec))
            } else if let Some(root) = group_index.and_then(|idx| idx.root_for(world, entity)) {
                (
                    Some(root.boundary_words(iso_axis, 0)),
                    Some(root.boundary_words(iso_axis, u32::MAX)),
                )
            } else {
                (Some([0, 0, 0, 0]), None)
            };

            let aw = atlas.width.max(1) as f32;
            let ah = atlas.height.max(1) as f32;
            let region_uv = pack_region_uv(
                sprite.rect.min().x / aw,
                sprite.rect.min().y / ah,
                sprite.rect.max().x / aw,
                sprite.rect.max().y / ah,
            );
            let instance = SpriteInstance {
                affine2_row0: affine.0,
                affine2_row1: affine.1,
                region_uv,
                pivot: [quantize_unorm16(pivot.x), quantize_unorm16(pivot.y)],
                color: encode_mask_alpha_cutoff(mask.alpha_cutoff),
                flags_atlas: pack_flags_atlas(false, false, atlas_idx),
                fill: [0; 4],
            };
            let mask_index = draws.len();
            draws.push(PreparedSpriteMaskDraw {
                mesh_sprite_id: valid_sprite_mesh(&sprite).map(|_| mask.sprite.id()),
                atlas_index: atlas_idx,
                filter_mode: entry.filter_mode,
                instance,
            });
            if let Some(inc) = scope_ops.0 {
                ops.push(ScheduledMaskOp {
                    boundary_key: inc,
                    mask_index,
                    op: MaskStencilOp::Increment,
                });
            }
            if let Some(dec) = scope_ops.1 {
                ops.push(ScheduledMaskOp {
                    boundary_key: dec,
                    mask_index,
                    op: MaskStencilOp::Decrement,
                });
            }
        },
    );
    (draws, ops)
}
