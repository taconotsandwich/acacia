//! CPU collection and the single extensible 2D painter-ordered render pass.
//!
//! The collect step iterates all entities with `SpriteRenderer +
//! GlobalTransform2D`, culls against the active `Camera2D` viewport, resolves
//! the effective sprite (via a registered `EffectiveSpriteContributor` such as
//! `acacia-animation2d`'s animator override, if present), applies the
//! `ParallaxOffset` (if present) at instance-emit time, derives the sort key
//! (with the `YSort` / `IsometricSort` depth breaking ties after the layer
//! and order, *not* via a separate system that mutates the renderer's
//! `order_in_layer`), and packs the result into a `Vec<CollectedSprite>`
//! ready for sort + upload.
//!
//! Atlas indices are assigned per-frame from a deterministic ordering of
//! `AssetId(TextureAtlas)` (sorted), so identical scenes produce identical
//! sort orders across runs (no hot-reload flicker).
//!
//! The GPU pass integration is registered through `RenderFeature::build` but
//! the heavy draw machinery (camera uniform buffer, pipeline cache, texture
//! bind groups) is the responsibility of the consuming pipeline crate — this
//! foundation focuses on the deterministic CPU collect path that's
//! independently testable.

use acacia_core::Aabb2D;
use std::collections::{HashMap, HashSet};

use acacia_core::{AssetId, Entity};
use acacia_ecs::RenderLayers;
use acacia_ecs::transform2d::GlobalTransform2D;
use acacia_ecs::world::World;
use acacia_gpu::GpuTextureId;
use acacia_loader::Handle;
use acacia_render::camera_pass_rect;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;
use acacia_render::target_settings::RenderTargetSettings;
use glam::Vec2;

use crate::atlas_index::SpriteAtlasIndex;
use crate::atlas_upload::SpriteAtlasTextures;
use crate::camera_jobs::camera2d_clears_color;
use crate::camera_selection::{Render2DView, active_render_camera2d, current_camera2d_job, render2d_view};
use crate::camera2d::{PixelsPerUnit, camera2d_clear_color, camera2d_target_size, viewport_rect};
use crate::effective_sprite::{EffectiveSpriteContributor, resolve_effective_sprite, snapshot_into};
use crate::instance::{SpriteInstance, pack_flags_atlas, pack_region_uv, quantize_color, quantize_unorm16};
use crate::parallax::ParallaxOffset;
use crate::pipeline::SpriteTargetSpace;
use crate::renderer::SpriteRenderer;
use crate::sort::sprite_sort_key;
use crate::sprite_asset::{Sprite, TextureAtlas};
use acacia_ecs::Active;
use acacia_render::sort_key::MAX_ATLAS_INDEX;

mod contributor;
pub(crate) mod motion;
#[cfg(feature = "lighting-2d")]
pub(crate) mod world_lighting;
pub use contributor::{
    CollectRenderDraws2D, PrepareRenderDraws2D, RenderDraw2D, RenderDrawContributor2D, RenderDrawRegistry2D,
    RenderPassTarget2D, SubmitRenderDraw2D,
};

/// One sprite ready to be drawn this frame. Carries enough atlas metadata
/// (GPU texture handle + alpha mode) for the render feature to bind the
/// right texture and pipeline without re-walking the world.
#[derive(Debug, Clone)]
pub struct CollectedSprite {
    /// Renderable identity for the current view's motion history.
    pub entity: Entity,
    /// Sort key (see [`crate::sort_key`]).
    pub sort_key: u128,
    /// The GPU-ready instance struct.
    pub instance: SpriteInstance,
    /// AssetId of the atlas this sprite renders against.
    pub atlas_asset: AssetId,
    /// GPU texture handle for the atlas. `None` means the atlas asset is
    /// loaded but its texture upload hasn't completed; the render feature
    /// skips draws in this case.
    pub atlas_texture: Option<acacia_gpu::GpuTextureId>,
    /// Alpha mode baked into the atlas at import time. Selects the matching
    /// blend pipeline.
    pub atlas_alpha_mode: crate::sprite_asset::SpriteAlphaEncoding,
    /// Asset-layer handle to this sprite's optional companion normal map.
    /// The frame-prep step resolves the handle's GPU texture into
    /// `normal_texture`. The resolver lives in `frame_prep` so the collect
    /// path stays pure-CPU without depending on the asset's GPU upload state.
    pub normal_map: Option<acacia_loader::Handle<acacia_image::Texture>>,
    /// Resolved GPU normal-map texture for this sprite. Filled during frame
    /// prep from `normal_map` + `SpriteNormalMapBindings`; `None` means the
    /// draw path should use the renderer's default neutral normal.
    pub normal_texture: Option<GpuTextureId>,
}

/// Collect output: sprites sorted ascending by `sort_key`, plus the per-
/// frame `atlas_index → AssetId(atlas)` map for binding atlases on submit.
#[derive(Debug, Clone, Default)]
pub struct CollectedFrame {
    pub sprites: Vec<CollectedSprite>,
    pub atlases: Vec<AssetId>,
}

struct Candidate {
    renderer: SpriteRenderer,
    effective_sprite: Handle<Sprite>,
    entity: Entity,
    position: Vec2,
    rotation: f32,
    scale: Vec2,
    /// The position the sprite sorts by: before any parallax offset, so
    /// parallax backgrounds keep their order as the camera moves.
    sort_position: Vec2,
}

#[derive(Default)]
pub(crate) struct SpriteCollectScratch {
    candidates: Vec<Candidate>,
    atlas_seen: HashSet<AssetId>,
    atlas_index_by_id: HashMap<AssetId, u32>,
    sprites_with_entity: Vec<(Entity, CollectedSprite)>,
    sprite_overrides: Vec<EffectiveSpriteContributor>,
}

/// Collect all visible sprites from the world into a sorted draw list.
///
/// Steps:
/// 1. Pick the active `Camera2D` (highest priority, then lower entity index) and compute its
///    viewport rect.
/// 2. Build a `(AssetId → atlas_index)` map across the frame, ordered by
///    sorted `AssetId` for determinism. Caps at 16M atlases per frame.
/// 3. For each entity with `SpriteRenderer + GlobalTransform2D + Sprite loaded`:
///    a. Compute effective world position (with `ParallaxOffset` if present).
///    b. Cull against the viewport using sprite bounds.
///    c. Resolve effective sprite handle (via a registered override if present).
///    d. Derive the sort depth (YSort / IsometricSort interpreted here).
///    e. Build the `SpriteInstance` and `sort_key`.
/// 4. Sort by `sort_key` ascending with `sort_unstable_by_key`.
pub fn collect_sprites(world: &World) -> CollectedFrame {
    let mut output = CollectedFrame::default();
    let mut scratch = SpriteCollectScratch::default();
    let view = active_render_camera2d(world).map(Render2DView::Camera2D);
    collect_sprites_into(world, view.as_ref(), None, &mut output, &mut scratch);
    output
}

pub(crate) fn collect_sprites_into(
    world: &World,
    view: Option<&Render2DView>,
    mut atlas_index: Option<&mut SpriteAtlasIndex>,
    output: &mut CollectedFrame,
    scratch: &mut SpriteCollectScratch,
) {
    output.sprites.clear();
    output.atlases.clear();
    scratch.candidates.clear();
    scratch.atlas_seen.clear();
    scratch.atlas_index_by_id.clear();
    scratch.sprites_with_entity.clear();
    snapshot_into(world, &mut scratch.sprite_overrides);

    let ppu = world
        .get_resource::<PixelsPerUnit>()
        .map(|ppu| *ppu)
        .unwrap_or_default();
    let atlas_textures = world.get_resource::<SpriteAtlasTextures>();
    let asset_server = world.get_resource::<acacia_loader::AssetServer>();

    // Loader-created `Handle::<TextureAtlas>::new(id)` instances are
    // independent of the asset server's tracked handles, so the sprite's
    // `atlas` field can stay `NotLoaded` even after the server has finished
    // loading. Resolve through the server's canonical handle table so
    // collect sees the loaded asset.
    let resolve_atlas = |atlas_handle: &acacia_loader::Handle<
        crate::sprite_asset::TextureAtlas,
    >|
     -> Option<std::sync::Arc<crate::sprite_asset::TextureAtlas>> {
        if let Some(atlas) = atlas_handle.get() {
            return Some(atlas);
        }
        let server = asset_server.as_ref()?;
        let canonical = server
            .get_handle::<crate::sprite_asset::TextureAtlas>(atlas_handle.id())
            .or_else(|| {
                server
                    .has_catalog_entry(atlas_handle.id())
                    .then(|| server.load::<crate::sprite_asset::TextureAtlas>(atlas_handle.id()))
            })?;
        canonical.get()
    };

    // Same fallback for the sprite handle itself. Scene-authored handles can
    // be raw `Handle::new(id)` values when the AssetServer was not present
    // during deserialization. Resolve through the server's canonical table or
    // start a catalog load so the handle can complete on a later frame.
    let resolve_sprite = |sprite_handle: &acacia_loader::Handle<crate::sprite_asset::Sprite>|
     -> Option<std::sync::Arc<crate::sprite_asset::Sprite>> {
        if let Some(sprite) = sprite_handle.get() {
            return Some(sprite);
        }
        let server = asset_server.as_ref()?;
        let canonical = server
            .get_handle::<crate::sprite_asset::Sprite>(sprite_handle.id())
            .or_else(|| {
                server
                    .has_catalog_entry(sprite_handle.id())
                    .then(|| server.load::<crate::sprite_asset::Sprite>(sprite_handle.id()))
            })?;
        canonical.get()
    };

    // 1. The layers the view sees and, for a `Camera2D`, the world rect it
    // shows. A 3D camera's view is not culled by bounds.
    let Some(view) = view else {
        return;
    };
    let (culling_mask, viewport) = match view {
        Render2DView::Camera2D(camera) => {
            let screen = camera2d_target_size(world, &camera.camera);
            let viewport = viewport_rect(&camera.camera, camera.transform.position, &screen, &ppu);
            (camera.camera.culling_mask, Some(viewport))
        }
        Render2DView::World3D { culling_mask, .. } => (*culling_mask, None),
    };

    // 2. Collect candidate entities first; we need the full set to build the
    // per-frame atlas index map deterministically.
    world.query_each::<(
        Entity,
        &SpriteRenderer,
        &GlobalTransform2D,
        Option<&ParallaxOffset>,
        Option<&RenderLayers>,
    ), Active, ()>(|(entity, renderer, transform, parallax, layers)| {
        if !renderer.is_visible() {
            return;
        }
        // A sprite without `RenderLayers` sits on the default layer.
        let layers = layers.copied().unwrap_or_default();
        if !layers.intersects(culling_mask) {
            return;
        }

        // Resolve the effective sprite handle (registered override or
        // authored), and check it's loaded.
        let sprite_handle = resolve_effective_sprite(&scratch.sprite_overrides, world, entity)
            .unwrap_or_else(|| renderer.sprite.clone());
        let Some(sprite) = resolve_sprite(&sprite_handle) else {
            return;
        };
        let Some(atlas) = resolve_atlas(&sprite.atlas) else {
            return;
        };

        // Effective world position (with parallax offset, if present).
        let parallax = parallax.map_or(Vec2::ZERO, |offset| offset.0);
        let effective_position = transform.position + parallax;

        // Cull: the bounds of the quad the sprite draws against the viewport.
        if let Some(viewport) = viewport {
            let affine = compose_affine(
                effective_position,
                transform.rotation,
                transform.scale,
                sprite_size_world(&sprite),
            );
            if !quad_bounds(affine, effective_pivot(renderer, &sprite)).intersects_open(&viewport) {
                return;
            }
        }

        let atlas_id = sprite.atlas.id();
        if scratch.atlas_seen.insert(atlas_id) {
            output.atlases.push(atlas_id);
        }
        if let Some(registry) = atlas_index.as_deref_mut() {
            let atlas_texture = atlas
                .gpu_texture
                .or_else(|| atlas_textures.as_ref().and_then(|cache| cache.get(atlas_id)));
            registry.register(atlas_id, atlas_texture, atlas.alpha_mode);
        }
        scratch.candidates.push(Candidate {
            renderer: renderer.clone(),
            effective_sprite: sprite_handle,
            entity,
            position: effective_position,
            rotation: transform.rotation,
            scale: transform.scale,
            sort_position: transform.position,
        });
        // Drop the local refs explicitly so we don't hold them while we
        // re-enter the world for the next entity.
        let _ = sprite;
        let _ = atlas;
    });

    // 3. Stable UUID-ordered atlas index map. When a persistent
    // `SpriteAtlasIndex` is supplied or present in the world, reuse its
    // indices so atlases keep the same index as sprites cull in and out;
    // otherwise merge any unseen atlases into UUID order.
    output.atlases.sort_by_key(|id| id.uuid());
    if let Some(registry) = atlas_index.as_deref() {
        scratch.atlas_index_by_id.reserve(
            output
                .atlases
                .len()
                .saturating_sub(scratch.atlas_index_by_id.capacity()),
        );
        for &id in &output.atlases {
            if let Some(idx) = registry.index_of(id) {
                scratch.atlas_index_by_id.insert(id, idx);
            }
        }
    } else if let Some(registry) = world.get_resource::<SpriteAtlasIndex>()
        && output.atlases.iter().all(|id| registry.index_of(*id).is_some())
    {
        scratch.atlas_index_by_id.reserve(
            output
                .atlases
                .len()
                .saturating_sub(scratch.atlas_index_by_id.capacity()),
        );
        for &id in &output.atlases {
            if let Some(idx) = registry.index_of(id) {
                scratch.atlas_index_by_id.insert(id, idx);
            }
        }
    } else {
        scratch.atlas_index_by_id.reserve(
            output
                .atlases
                .len()
                .saturating_sub(scratch.atlas_index_by_id.capacity()),
        );
        for (i, id) in output.atlases.iter().enumerate() {
            let idx = (i as u32).min(MAX_ATLAS_INDEX);
            scratch.atlas_index_by_id.insert(*id, idx);
        }
    }

    // 4. Build instances + sort keys. Track the source entity alongside each
    // CollectedSprite so we can tie-break the sort deterministically when
    // multiple sprites share the same key.
    scratch.sprites_with_entity.reserve(
        scratch
            .candidates
            .len()
            .saturating_sub(scratch.sprites_with_entity.capacity()),
    );
    for c in scratch.candidates.drain(..) {
        // Re-resolve sprite + atlas (we already validated they're loaded).
        // Use the collect-time effective sprite so animator overrides land in
        // the instance instead of the renderer's authored sprite.
        let Some(sprite) = resolve_sprite(&c.effective_sprite) else {
            continue;
        };
        let Some(atlas) = resolve_atlas(&sprite.atlas) else {
            continue;
        };

        let atlas_index = *scratch.atlas_index_by_id.get(&sprite.atlas.id()).unwrap_or(&0);
        let sort_key = sprite_sort_key(world, c.entity, &c.renderer, c.sort_position, &atlas, atlas_index);

        let instance = build_instance(
            &c.renderer,
            c.position,
            c.rotation,
            c.scale,
            &sprite,
            &atlas,
            atlas_index,
        );
        // Prefer the atlas's own `gpu_texture` field (tests hand-populate it).
        // Fall back to the side-table cache populated by
        // `upload_sprite_atlas_textures_system` so runtime-loaded atlases
        // resolve through the asset → Texture → GPU bridge.
        let atlas_texture = atlas
            .gpu_texture
            .or_else(|| atlas_textures.as_ref().and_then(|cache| cache.get(sprite.atlas.id())));
        scratch.sprites_with_entity.push((
            c.entity,
            CollectedSprite {
                entity: c.entity,
                sort_key,
                instance,
                atlas_asset: sprite.atlas.id(),
                atlas_texture,
                atlas_alpha_mode: atlas.alpha_mode,
                normal_map: sprite.normal_map.clone(),
                normal_texture: None,
            },
        ));
    }

    // Tie-break by entity so sprites with identical sort_keys land in a
    // stable order across runs. `sort_unstable_by_key` does not preserve
    // insertion order, so without this tie-break the relative order of
    // tied sprites depends on the unstable-sort implementation.
    scratch
        .sprites_with_entity
        .sort_unstable_by_key(|(e, s)| (s.sort_key, *e));
    output
        .sprites
        .extend(scratch.sprites_with_entity.drain(..).map(|(_, s)| s));
}

/// Build a `SpriteInstance` from a collected renderer + sprite + atlas.
///
/// The 2D affine encodes the composition `T(position) * R(rotation) *
/// S(scale * sprite_size_world)`, so the shader can do `world = affine *
/// (quad_corner - pivot)` and land in world space with the entity's full
/// translate/rotate/scale applied. Sprite-size-in-world scaling is folded
/// into the scale factor so the quad's `[0, 1]²` corners map to a `world_w
/// × world_h` rectangle around the pivot.
fn build_instance(
    renderer: &SpriteRenderer,
    position: Vec2,
    rotation: f32,
    scale: Vec2,
    sprite: &Sprite,
    atlas: &TextureAtlas,
    atlas_index: u32,
) -> SpriteInstance {
    let pivot = effective_pivot(renderer, sprite);
    let (affine_row0, affine_row1) = compose_affine(position, rotation, scale, sprite_size_world(sprite));

    // Region UV in atlas-normalized coords. `sprite.rect` is in atlas pixels;
    // divide by atlas dimensions to get [0, 1] UVs.
    let aw = atlas.width.max(1) as f32;
    let ah = atlas.height.max(1) as f32;
    let u0 = sprite.rect.min.x / aw;
    let v0 = sprite.rect.min.y / ah;
    let u1 = sprite.rect.max.x / aw;
    let v1 = sprite.rect.max.y / ah;

    SpriteInstance {
        affine2_row0: affine_row0,
        affine2_row1: affine_row1,
        region_uv: pack_region_uv(u0, v0, u1, v1),
        pivot: [quantize_unorm16(pivot.x), quantize_unorm16(pivot.y)],
        color: quantize_color([renderer.color.r, renderer.color.g, renderer.color.b, renderer.color.a]),
        flags_atlas: pack_flags_atlas(renderer.flip_x(), renderer.flip_y(), atlas_index),
        fill: quantize_color([renderer.fill.r, renderer.fill.g, renderer.fill.b, renderer.fill.a]),
    }
}

/// The pivot a sprite draws around: the asset's when the renderer uses it,
/// otherwise the renderer's override, clamped to the unit square the
/// instance stores it in.
fn effective_pivot(renderer: &SpriteRenderer, sprite: &Sprite) -> Vec2 {
    let pivot = if renderer.flags.get(crate::renderer::FLAG_USE_ASSET_PIVOT) {
        sprite.pivot
    } else {
        renderer.pivot
    };
    pivot.clamp(Vec2::ZERO, Vec2::ONE)
}

/// A sprite's size in world units: its rect's pixels over its pixels per
/// unit.
fn sprite_size_world(sprite: &Sprite) -> Vec2 {
    let ppu = sprite.pixels_per_unit.max(f32::EPSILON);
    Vec2::new(sprite.rect.width() / ppu, sprite.rect.height() / ppu)
}

/// The world-space box around the quad the shader draws: each corner of
/// `[0, 1]²` placed at `affine * (corner - pivot)`.
fn quad_bounds((row0, row1): ([f32; 3], [f32; 3]), pivot: Vec2) -> Aabb2D {
    let corners = [Vec2::ZERO, Vec2::X, Vec2::Y, Vec2::ONE].map(|corner| {
        let local = corner - pivot;
        Vec2::new(
            row0[0] * local.x + row0[1] * local.y + row0[2],
            row1[0] * local.x + row1[1] * local.y + row1[2],
        )
    });
    Aabb2D::new(
        corners.into_iter().fold(Vec2::INFINITY, Vec2::min),
        corners.into_iter().fold(Vec2::NEG_INFINITY, Vec2::max),
    )
}

/// Compose the 2×3 row-major affine `T(position) * R(rotation) * S(scale *
/// sprite_size_world)` used by the shader. Extracted from `build_instance`
/// for direct unit testing.
///
///   M = [ cos·sx   -sin·sy   tx ]
///       [ sin·sx    cos·sy   ty ]
///
/// where `sx = scale.x * sprite_size_world.x`, `sy = scale.y *
/// sprite_size_world.y`, `(tx, ty) = position`. Positive rotation is
/// counter-clockwise in world space (standard glam convention; +Y up).
///
/// Pivot subtraction happens in the shader (`world = affine * (corner -
/// pivot)`), not in this matrix — the affine maps a pivot-relative
/// `[-pivot, 1-pivot]²` quad into world space.
///
/// Under non-uniform scale (`sx ≠ sy`) the resulting quad is a parallelogram
/// rather than a rectangle once `rotation ≠ 0` — that's the intended
/// `T·R·S` semantics and matches glam's `Affine2::from_scale_angle_translation`.
/// The world-space CCW convention assumes the camera's view-projection does
/// not flip Y; the default `Camera2D` orthographic projection is consistent
/// with this.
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

include!("render_feature/feature.rs");
#[cfg(test)]
#[path = "tests/render_feature/mod.rs"]
mod tests;
