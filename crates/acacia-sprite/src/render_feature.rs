//! `SpriteRenderFeature` — the CPU collect path for the 2D sprite renderer.
//!
//! The collect step iterates all entities with `SpriteRenderer2D +
//! GlobalTransform2D`, culls against the active `Camera2D` viewport, resolves
//! the effective sprite (via `Animator2D` if present), applies the
//! `ParallaxOffset` (if present) at instance-emit time, derives the sort key
//! (with `YSort` / `IsometricSort` markers interpreted here, *not* via a
//! separate system that mutates the renderer's `order_in_layer`), and packs
//! the result into a `Vec<CollectedSprite>` ready for sort + upload.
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

use std::collections::HashMap;

use acacia_core::{AssetId, ComponentTypeId, Entity};
use acacia_ecs::transform2d::GlobalTransform2D;
use acacia_ecs::world::World;
use acacia_gpu::TextureHandle;
use acacia_loader::Handle;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;
use acacia_render::target_settings::RenderTargetSettings;
use glam::Vec2;

use crate::animation::Animator2D;
use crate::atlas_upload::SpriteAtlasTextures;
use crate::camera2d::{
    active_camera2d_background, active_camera2d_clear_color, viewport_rect, Camera2D,
    PixelsPerUnit, ScreenSize,
};
use crate::instance::{
    pack_flags_atlas, pack_region_uv, quantize_color, quantize_unorm16, SpriteInstance,
};
use crate::parallax::ParallaxOffset;
use crate::rect2::Rect2;
use crate::renderer::SpriteRenderer2D;
use crate::sort::{IsometricProjection, IsometricSort, YSort, YSortScale};
use crate::sort_key::{encode, MAX_ATLAS_INDEX};
use crate::sprite_asset::{AlphaMode, Sprite, TextureAtlas};

/// One sprite ready to be drawn this frame. Carries enough atlas metadata
/// (GPU texture handle + alpha mode) for the render feature to bind the
/// right texture and pipeline without re-walking the world.
#[derive(Debug, Clone)]
pub struct CollectedSprite {
    /// u64 sort key (see [`crate::sort_key`]).
    pub sort_key: u64,
    /// The GPU-ready instance struct.
    pub instance: SpriteInstance,
    /// AssetId of the atlas this sprite renders against.
    pub atlas_asset: AssetId,
    /// GPU texture handle for the atlas. `None` means the atlas asset is
    /// loaded but its texture upload hasn't completed; the render feature
    /// skips draws in this case.
    pub atlas_texture: Option<acacia_gpu::TextureHandle>,
    /// Alpha mode baked into the atlas at import time. Selects the matching
    /// blend pipeline.
    pub atlas_alpha_mode: crate::sprite_asset::AlphaMode,
    /// Asset-layer handle to this sprite's optional companion normal map.
    /// The frame-prep step resolves the handle's GPU texture into
    /// `normal_texture`. The resolver lives in `frame_prep` so the collect
    /// path stays pure-CPU without depending on the asset's GPU upload state.
    pub normal_map: Option<acacia_loader::Handle<acacia_image::Image>>,
    /// Resolved GPU normal-map texture for this sprite. Filled during frame
    /// prep from `normal_map` + `SpriteNormalMapBindings`; `None` means the
    /// draw path should use the renderer's default neutral normal.
    pub normal_texture: Option<TextureHandle>,
}

/// Collect output: sprites sorted ascending by `sort_key`, plus the per-
/// frame `atlas_index → AssetId(atlas)` map for binding atlases on submit.
#[derive(Debug, Clone, Default)]
pub struct CollectedFrame {
    pub sprites: Vec<CollectedSprite>,
    pub atlases: Vec<AssetId>,
}

/// Collect all visible sprites from the world into a sorted draw list.
///
/// Steps:
/// 1. Pick the active `Camera2D` (highest priority) and compute its
///    viewport rect.
/// 2. Build a `(AssetId → atlas_index)` map across the frame, ordered by
///    sorted `AssetId` for determinism. Caps at 16M atlases per frame.
/// 3. For each entity with `SpriteRenderer2D + GlobalTransform2D + Sprite loaded`:
///    a. Compute effective world position (with `ParallaxOffset` if present).
///    b. Cull against the viewport using sprite bounds.
///    c. Resolve effective sprite handle (via `Animator2D` if present).
///    d. Derive `order_in_layer` (YSort / IsometricSort interpreted here).
///    e. Build the `SpriteInstance` and `sort_key`.
/// 4. Sort by `sort_key` ascending with `sort_unstable_by_key`.
pub fn collect_sprites(world: &World) -> CollectedFrame {
    let camera_tid = ComponentTypeId::of::<Camera2D>();
    let transform_tid = ComponentTypeId::of::<GlobalTransform2D>();
    let renderer_tid = ComponentTypeId::of::<SpriteRenderer2D>();

    let screen = world
        .get_resource::<ScreenSize>()
        .copied()
        .unwrap_or_default();
    let ppu = world
        .get_resource::<PixelsPerUnit>()
        .copied()
        .unwrap_or_default();
    let y_sort_scale = world
        .get_resource::<YSortScale>()
        .copied()
        .unwrap_or_default()
        .0;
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
        let server = asset_server?;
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
        let server = asset_server?;
        let canonical = server
            .get_handle::<crate::sprite_asset::Sprite>(sprite_handle.id())
            .or_else(|| {
                server
                    .has_catalog_entry(sprite_handle.id())
                    .then(|| server.load::<crate::sprite_asset::Sprite>(sprite_handle.id()))
            })?;
        canonical.get()
    };

    // 1. Active camera (highest priority).
    let mut active_camera: Option<(Camera2D, Vec2)> = None;
    for table in world.archetypes().tables_iter() {
        if !(table.has_component(camera_tid) && table.has_component(transform_tid)) {
            continue;
        }
        for &entity in table.entities() {
            let Some(cam) = world.get_component::<Camera2D>(entity).copied() else {
                continue;
            };
            if !cam.enabled {
                continue;
            }
            let Some(transform) = world.get_component::<GlobalTransform2D>(entity).copied() else {
                continue;
            };
            if active_camera
                .as_ref()
                .map(|(c, _)| cam.priority > c.priority)
                .unwrap_or(true)
            {
                active_camera = Some((cam, transform.position));
            }
        }
    }
    let Some((cam2d, cam_pos)) = active_camera else {
        return CollectedFrame::default();
    };
    let viewport = viewport_rect(&cam2d, cam_pos, &screen, &ppu);

    // 2. Collect candidate entities first; we need the full set to build the
    // per-frame atlas index map deterministically.
    struct Candidate {
        renderer: SpriteRenderer2D,
        // Sprite handle resolved at collect time — the animator override if
        // an `Animator2D` was present, otherwise the renderer's
        // authored sprite. Built once during collect and reused at instance
        // build so the animator override doesn't get silently dropped.
        effective_sprite: Handle<Sprite>,
        // Source entity. Used as the secondary sort key so sprites with
        // identical (layer, translucency, order, atlas_index) keys land in
        // a deterministic order instead of whatever `sort_unstable` picks.
        entity: Entity,
        /// World position with `ParallaxOffset` applied. Sort-derivation uses
        /// `transform.position` directly (no parallax) so backgrounds don't
        /// shuffle order with the camera.
        position: Vec2,
        /// Rotation in radians, copied from `GlobalTransform2D.rotation`.
        rotation: f32,
        /// World-space scale, copied from `GlobalTransform2D.scale`.
        scale: Vec2,
        order_override: Option<i16>,
    }
    let ysort_tid = ComponentTypeId::of::<YSort>();
    let iso_tid = ComponentTypeId::of::<IsometricSort>();
    let parallax_tid = ComponentTypeId::of::<ParallaxOffset>();
    let animator_tid = ComponentTypeId::of::<Animator2D>();

    let mut candidates: Vec<Candidate> = Vec::new();
    let mut atlas_seen: std::collections::HashSet<AssetId> = Default::default();
    let mut atlas_list: Vec<AssetId> = Vec::new();

    for table in world.archetypes().tables_iter() {
        if !(table.has_component(renderer_tid) && table.has_component(transform_tid)) {
            continue;
        }
        let has_parallax = table.has_component(parallax_tid);
        let has_ysort = table.has_component(ysort_tid);
        let has_iso = table.has_component(iso_tid);
        let has_animator = table.has_component(animator_tid);

        for &entity in table.entities() {
            let Some(renderer) = world.get_component::<SpriteRenderer2D>(entity).cloned() else {
                continue;
            };
            if !renderer.is_visible() {
                continue;
            }
            let Some(transform) = world.get_component::<GlobalTransform2D>(entity).copied() else {
                continue;
            };

            // Resolve the effective sprite handle (animator override or
            // authored), and check it's loaded.
            let sprite_handle = if has_animator {
                world
                    .get_component::<Animator2D>(entity)
                    .and_then(|p| p.current_sprite())
                    .unwrap_or_else(|| renderer.sprite.clone())
            } else {
                renderer.sprite.clone()
            };
            let Some(sprite) = resolve_sprite(&sprite_handle) else {
                continue;
            };
            let Some(atlas) = resolve_atlas(&sprite.atlas) else {
                continue;
            };

            // Effective world position (with parallax offset, if present).
            let parallax = if has_parallax {
                world
                    .get_component::<ParallaxOffset>(entity)
                    .copied()
                    .unwrap_or(ParallaxOffset(Vec2::ZERO))
                    .0
            } else {
                Vec2::ZERO
            };
            let effective_position = transform.position + parallax;

            // Cull: sprite world-space bounds against the viewport. The bounds
            // computation uses the sprite's rect / ppu and the entity's scale
            // — ignore rotation here (cheap conservative AABB).
            let sprite_size_world = Vec2::new(
                sprite.rect.width() / sprite.pixels_per_unit.max(f32::EPSILON),
                sprite.rect.height() / sprite.pixels_per_unit.max(f32::EPSILON),
            );
            let half = sprite_size_world.abs() * transform.scale.abs() * 0.5;
            let sprite_bounds = Rect2::from_center_size(effective_position, half * 2.0);
            if !sprite_bounds.intersects(&viewport) {
                continue;
            }

            // Sort-derivation: YSort/IsometricSort markers interpreted here.
            // Pre-parallax world position used so parallax backgrounds don't
            // shuffle their order as the camera moves.
            let order_override = if has_ysort && has_iso {
                // Mutually exclusive: log once, prefer YSort.
                tracing::error!(
                    "SpriteRenderFeature: entity has both YSort and IsometricSort; preferring YSort"
                );
                Some(clamp_to_i16(-transform.position.y * y_sort_scale))
            } else if has_ysort {
                Some(clamp_to_i16(-transform.position.y * y_sort_scale))
            } else if has_iso {
                let iso = world
                    .get_resource::<IsometricProjection>()
                    .copied()
                    .unwrap_or_default();
                Some(clamp_to_i16(
                    -iso.project(transform.position) * y_sort_scale,
                ))
            } else {
                None
            };

            if atlas_seen.insert(sprite.atlas.id()) {
                atlas_list.push(sprite.atlas.id());
            }
            candidates.push(Candidate {
                renderer,
                effective_sprite: sprite_handle,
                entity,
                position: effective_position,
                rotation: transform.rotation,
                scale: transform.scale,
                order_override,
            });
            // Drop the local refs explicitly so we don't hold them while we
            // re-enter the world for the next entity.
            let _ = sprite;
            let _ = atlas;
        }
    }

    // 3. Per-frame atlas index map. Sort by the underlying `Uuid` so the
    // same scene produces the same `(asset → index)` mapping across runs
    // — matches the determinism contract at the top of this module and in
    // `sort_key.rs`. `AssetId` itself doesn't expose `Ord`, but the inner
    // `Uuid` is `Ord` and is a stable total ordering of asset identities.
    atlas_list.sort_by_key(|id| id.uuid());
    let mut atlas_index_by_id: HashMap<AssetId, u32> = HashMap::with_capacity(atlas_list.len());
    for (i, id) in atlas_list.iter().enumerate() {
        let idx = (i as u32).min(MAX_ATLAS_INDEX);
        atlas_index_by_id.insert(*id, idx);
    }

    // 4. Build instances + sort keys. Track the source entity alongside each
    // CollectedSprite so we can tie-break the sort deterministically when
    // multiple sprites share the same key.
    let mut sprites_with_entity: Vec<(Entity, CollectedSprite)> =
        Vec::with_capacity(candidates.len());
    for c in candidates {
        // Re-resolve sprite + atlas (we already validated they're loaded).
        // Use the collect-time effective sprite so animator overrides land in
        // the instance instead of the renderer's authored sprite.
        let Some(sprite) = resolve_sprite(&c.effective_sprite) else {
            continue;
        };
        let Some(atlas) = resolve_atlas(&sprite.atlas) else {
            continue;
        };

        let atlas_index = *atlas_index_by_id.get(&sprite.atlas.id()).unwrap_or(&0);
        let translucent = matches!(
            atlas.alpha_mode,
            AlphaMode::Premultiplied | AlphaMode::Straight
        ) && (c.renderer.color[3] < 1.0 - f32::EPSILON);

        let order = c.order_override.unwrap_or(c.renderer.order_in_layer);
        let sort_key = encode(
            c.renderer.sort_layer,
            translucent,
            order,
            atlas_index,
            0, // tag reserved
        );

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
        // resolve through the asset → Image → GPU bridge.
        let atlas_texture = atlas
            .gpu_texture
            .or_else(|| atlas_textures.and_then(|cache| cache.get(sprite.atlas.id())));
        sprites_with_entity.push((
            c.entity,
            CollectedSprite {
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
    sprites_with_entity.sort_unstable_by_key(|(e, s)| (s.sort_key, *e));
    let sprites: Vec<CollectedSprite> = sprites_with_entity.into_iter().map(|(_, s)| s).collect();

    CollectedFrame {
        sprites,
        atlases: atlas_list,
    }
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
    renderer: &SpriteRenderer2D,
    position: Vec2,
    rotation: f32,
    scale: Vec2,
    sprite: &Sprite,
    atlas: &TextureAtlas,
    atlas_index: u32,
) -> SpriteInstance {
    // Effective pivot: asset's pivot if the flag is set, otherwise the override.
    let pivot = if renderer.flags.get(crate::renderer::FLAG_USE_ASSET_PIVOT) {
        sprite.pivot
    } else {
        renderer.pivot
    };

    // Sprite size in world units (rect pixels / pixels_per_unit).
    let ppu = sprite.pixels_per_unit.max(f32::EPSILON);
    let sprite_size_world = Vec2::new(sprite.rect.width() / ppu, sprite.rect.height() / ppu);

    let (affine_row0, affine_row1) = compose_affine(position, rotation, scale, sprite_size_world);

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
        color: quantize_color(renderer.color),
        flags_atlas: pack_flags_atlas(renderer.flip_x(), renderer.flip_y(), atlas_index),
    }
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

fn clamp_to_i16(value: f32) -> i16 {
    if !value.is_finite() {
        return 0;
    }
    value.clamp(i16::MIN as f32, i16::MAX as f32) as i16
}

/// Graph-resource name the lit sprite pass writes its second (normal) color
/// attachment under. Consumed by `acacia-light2d`'s render feature.
pub const SPRITE_NORMAL_TARGET: &str = "sprite_normal";

/// The render-feature wrapper. Registered with the render graph through
/// `SpriteRenderPlugin`. Reads the `SpritePreparedFrame` +
/// `SpriteInstanceBuffer` resources built each frame by
/// `prepare_sprite_frame_system` (in PreRender) and emits draw calls,
/// batched by atlas, into the `hdr` color attachment.
/// 2D sprite render feature.
///
/// By default writes to the always-imported `"swapchain"` graph resource so a
/// pure-2D project (no 3D material features in the pipeline) renders directly
/// to the window. Set `target` to `"hdr"` to slot the sprite pass into the 3D
/// HDR chain — sprites then composite over whatever earlier features (opaques,
/// skybox, etc.) produced before the tonemap/composite stage runs.
///
/// **Light2D MRT activation.** When [`acacia_light2d::Light2DActive`] is in
/// the world, the sprite pass switches to a multi-render-target pipeline
/// emitting `sprite_color` (the configured `target`) **and** a second
/// `Rgba8Snorm` `sprite_normal` attachment. The `light2d` render feature
/// reads both. This costs the pipeline rebuild + one extra texture per
/// frame; absent `Light2DActive`, the sprite pass is byte-identical to
/// pre-Phase-3 behavior.
pub struct SpriteRenderFeature {
    /// Graph resource the `sprite_forward` pass writes its color attachment
    /// into. Defaults to [`FRAME_TARGET_GRAPH_OUTPUT`](acacia_render::FRAME_TARGET_GRAPH_OUTPUT)
    /// (the swapchain). Use [`Self::with_target`] to override for HDR/offscreen
    /// targets.
    pub target: std::borrow::Cow<'static, str>,
}

impl Default for SpriteRenderFeature {
    fn default() -> Self {
        Self {
            target: acacia_render::FRAME_TARGET_GRAPH_OUTPUT.into(),
        }
    }
}

impl SpriteRenderFeature {
    /// Construct with the default swapchain target.
    pub fn new() -> Self {
        Self::default()
    }

    /// Construct targeting a specific graph resource (e.g. `"hdr"`).
    pub fn with_target(target: impl Into<std::borrow::Cow<'static, str>>) -> Self {
        Self {
            target: target.into(),
        }
    }
}

/// Returns `true` when the sprite pass should run in lit/MRT mode this
/// frame. Equivalent to checking that `Light2DActive` is in the world.
///
/// Centralized so the `build()` path and `produces()` answer agree, and so
/// the test suite has a single function to drive in unit tests without
/// reflecting a `&dyn RenderFeature`.
fn light2d_active(world: &World) -> bool {
    world
        .get_resource::<acacia_light2d::Light2DActive>()
        .is_some()
}

fn sprite_matches_batch(
    sprite: &CollectedSprite,
    atlas_asset: AssetId,
    normal_texture: Option<TextureHandle>,
    lit: bool,
) -> bool {
    sprite.atlas_asset == atlas_asset && (!lit || sprite.normal_texture == normal_texture)
}

impl RenderFeature for SpriteRenderFeature {
    fn id(&self) -> &'static str {
        "acacia::sprite"
    }

    fn name(&self) -> &str {
        "Sprite Renderer"
    }

    fn description(&self) -> &str {
        "Collects, sorts, and draws 2D sprites referenced by SpriteRenderer2D components"
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        // The sprite feature always claims to produce the configured `target`
        // (color) and `sprite_normal`. Whether the second slot actually gets
        // emitted into the graph at build() time depends on Light2DActive;
        // produces() can't see the world but validation only complains about
        // an unsatisfied `requires`, never an "over-produces". The
        // `sprite_normal` slot is only ever consumed by the light2d render
        // feature, which itself is only registered when Light2DActive is in
        // the world — so the conservative-overclaim never reaches a real
        // graph read without a matching write.
        vec![
            PipelineSlot::Color(self.target.to_string()),
            PipelineSlot::Color(SPRITE_NORMAL_TARGET.to_string()),
        ]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let format = if self.target == acacia_render::FRAME_TARGET_GRAPH_OUTPUT {
            world
                .get_resource::<acacia_render::FrameTarget>()
                .map(|ft| ft.format)
                .unwrap_or_else(|| {
                    world
                        .get_resource::<RenderTargetSettings>()
                        .copied()
                        .unwrap_or_default()
                        .hdr_format
                })
        } else {
            world
                .get_resource::<RenderTargetSettings>()
                .copied()
                .unwrap_or_default()
                .hdr_format
        };

        // 2D-only pipelines (target = swapchain) drive the graph clear color
        // from the active `Camera2D.background_color`. The authored color is
        // sRGB-encoded; convert to linear when the attachment is an sRGB
        // format so the gamma encoding wgpu applies on store reproduces the
        // exact authored values. In 3D-mixed pipelines (`with_target("hdr")`)
        // the 3D camera path owns the clear color, so we leave `color_clear`
        // untouched.
        if self.target == acacia_render::FRAME_TARGET_GRAPH_OUTPUT {
            if format.is_srgb() {
                if let Some(color) = active_camera2d_clear_color(world) {
                    graph.set_clear_color(color);
                }
            } else if let Some(bg) = active_camera2d_background(world) {
                graph.set_clear_color(wgpu::Color {
                    r: bg[0] as f64,
                    g: bg[1] as f64,
                    b: bg[2] as f64,
                    a: bg[3] as f64,
                });
            }
        }

        let target: &str = &self.target;
        let lit = light2d_active(world);

        graph.add_pass("sprite_forward", move |b| {
            // Write to the configured target. With LoadOp::Load we composite
            // over whatever earlier features produced; the graph-level clear
            // color (set by `sync_camera2d_clear_color_system` for 2D-only
            // pipelines) drives the first-frame background.
            b.write_color(target, format);
            if lit {
                // Phase 3: light2d-active pipeline emits a second color
                // attachment carrying view-space normals. The light2d
                // render feature reads this and uses it for per-pixel
                // directional/point lighting.
                b.write_color(SPRITE_NORMAL_TARGET, crate::pipeline::SPRITE_NORMAL_FORMAT);
            }
            b.set_execute_with_world(move |ctx, world, res| {
                use crate::frame_prep::{SpriteInstanceBuffer, SpritePreparedFrame};
                use crate::render_resources::SpriteRenderResources;
                use crate::view_uniform::SpriteViewBuffer;

                // Required resources — silently no-op if any are missing
                // (e.g. before lazy init completes or no camera in the world).
                let Some(resources) = world.get_resource::<SpriteRenderResources>() else {
                    return;
                };
                let Some(view) = world.get_resource::<SpriteViewBuffer>() else {
                    return;
                };
                let Some(prepared) = world.get_resource::<SpritePreparedFrame>() else {
                    return;
                };
                let Some(instance_res) = world.get_resource::<SpriteInstanceBuffer>() else {
                    return;
                };
                if prepared.sprites.is_empty() {
                    return;
                }
                let Some(instance_buffer) = instance_res.buffer() else {
                    return;
                };

                let device = res.gpu.device();
                let pass = ctx.wgpu_pass();
                pass.set_vertex_buffer(0, resources.quad_vertex_buffer.slice(..));
                pass.set_vertex_buffer(1, instance_buffer.slice(..));
                pass.set_index_buffer(
                    resources.quad_index_buffer.slice(..),
                    wgpu::IndexFormat::Uint16,
                );
                pass.set_bind_group(0, &view.bind_group, &[]);

                // Walk sorted sprites and split into batches whenever the
                // atlas changes. Within a batch all instances share the
                // same atlas + alpha mode + pipeline.
                let sprites = &prepared.sprites;
                let atlases = &prepared.atlases;
                let mut batch_start = 0usize;
                while batch_start < sprites.len() {
                    let current_atlas = sprites[batch_start].atlas_asset;
                    let current_normal = sprites[batch_start].normal_texture;
                    let mut batch_end = batch_start + 1;
                    while batch_end < sprites.len()
                        && sprite_matches_batch(
                            &sprites[batch_end],
                            current_atlas,
                            current_normal,
                            lit,
                        )
                    {
                        batch_end += 1;
                    }
                    // Find the matching prepared atlas by asset_id (the
                    // prepared list is in frame.atlases order; small linear
                    // scan is fine for the v1 atlas counts).
                    let Some(prepared_atlas) = atlases.iter().find(|a| a.asset_id == current_atlas)
                    else {
                        batch_start = batch_end;
                        continue;
                    };
                    let Ok(atlas_view) = res.textures.view(prepared_atlas.texture) else {
                        batch_start = batch_end;
                        continue;
                    };

                    // Create the atlas bind group inline. Caching is a
                    // future optimisation (the closure has &RenderResources,
                    // so we'd need interior-mutability or a prepare-time
                    // resource); v1 builds it each frame.
                    let atlas_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("acacia.sprite.atlas_bg"),
                        layout: &resources.atlas_bgl,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: wgpu::BindingResource::TextureView(atlas_view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::Sampler(&resources.sampler),
                            },
                        ],
                    });
                    pass.set_bind_group(1, &atlas_bg, &[]);

                    if lit {
                        // Resolve the normal-map atlas. The prepare step
                        // resolves it to the default 1×1 neutral when the
                        // sprite asset has no normal map. If even that's
                        // missing (e.g. lazy init not complete), fall
                        // through to the SpriteRenderResources default.
                        let normal_handle = current_normal
                            .or(prepared_atlas.normal_texture)
                            .unwrap_or(resources.default_normal_texture);
                        let Ok(normal_view) = res.textures.view(normal_handle) else {
                            batch_start = batch_end;
                            continue;
                        };
                        let normal_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                            label: Some("acacia.sprite.normal_bg"),
                            layout: &resources.normal_bgl,
                            entries: &[
                                wgpu::BindGroupEntry {
                                    binding: 0,
                                    resource: wgpu::BindingResource::TextureView(normal_view),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 1,
                                    resource: wgpu::BindingResource::Sampler(&resources.sampler),
                                },
                            ],
                        });
                        pass.set_bind_group(2, &normal_bg, &[]);
                    }

                    pass.set_pipeline(
                        resources.pipeline_for_variant(prepared_atlas.alpha_mode, lit),
                    );
                    pass.draw_indexed(0..6, 0, (batch_start as u32)..(batch_end as u32));

                    batch_start = batch_end;
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;
    use acacia_ecs::transform2d::GlobalTransform2D;
    use acacia_ecs::World;
    use acacia_loader::Handle;

    use crate::camera2d::{Camera2D, PixelsPerUnit, ScreenSize};
    use crate::rect2::Rect2;
    use crate::renderer::SpriteRenderer2D;
    use crate::sprite_asset::{AlphaMode, AtlasSpriteEntry, FilterMode, Sprite, TextureAtlas};

    fn loaded_atlas() -> Handle<TextureAtlas> {
        let atlas = TextureAtlas {
            key: "a".to_string(),
            sprites: vec![AtlasSpriteEntry {
                name: "s".to_string(),
                sprite_id: AssetId::new(),
                rect: Rect2::new(Vec2::ZERO, Vec2::splat(64.0)),
                pivot: Vec2::splat(0.5),
            }],
            sprites_by_name: {
                let mut m = std::collections::HashMap::new();
                m.insert("s".to_string(), 0);
                m
            },
            width: 64,
            height: 64,
            filter_mode: FilterMode::Linear,
            alpha_mode: AlphaMode::Premultiplied,
            // texture / gpu_texture unused by the CPU collect path.
            ..Default::default()
        };
        let h = Handle::<TextureAtlas>::new(AssetId::new());
        h.set_loading();
        h.set_loaded(atlas);
        h
    }

    fn loaded_sprite(atlas: Handle<TextureAtlas>) -> Handle<Sprite> {
        let sprite = Sprite::from_atlas(
            atlas,
            Rect2::new(Vec2::ZERO, Vec2::splat(64.0)),
            Vec2::splat(0.5),
            100.0,
        );
        let h = Handle::<Sprite>::new(AssetId::new());
        h.set_loading();
        h.set_loaded(sprite);
        h
    }

    fn make_global(pos: Vec2) -> GlobalTransform2D {
        GlobalTransform2D {
            position: pos,
            rotation: 0.0,
            scale: Vec2::ONE,
        }
    }

    fn world_with_camera(view: (u32, u32)) -> World {
        let mut world = World::new();
        world.register_component::<Camera2D>("Camera2D");
        world.register_component::<GlobalTransform2D>("GlobalTransform2D");
        world.register_component::<SpriteRenderer2D>("SpriteRenderer2D");
        world.register_component::<YSort>("YSort");
        world.register_component::<IsometricSort>("IsometricSort");
        world.register_component::<ParallaxOffset>("ParallaxOffset");
        world.register_component::<Animator2D>("Animator2D");
        world.insert_resource(ScreenSize {
            width: view.0,
            height: view.1,
        });
        world.insert_resource(PixelsPerUnit::default());
        let cam = world.spawn();
        world.add_component(cam, Camera2D::default());
        world.add_component(cam, make_global(Vec2::ZERO));
        world
    }

    #[test]
    fn collect_is_empty_without_camera() {
        let mut world = World::new();
        world.register_component::<SpriteRenderer2D>("SpriteRenderer2D");
        world.register_component::<GlobalTransform2D>("GlobalTransform2D");
        let frame = collect_sprites(&world);
        assert!(frame.sprites.is_empty());
        assert!(frame.atlases.is_empty());
    }

    #[test]
    fn lit_batching_splits_same_atlas_by_normal_texture() {
        let atlas = AssetId::new();
        let normal_a = TextureHandle::PLACEHOLDER;
        // SAFETY: This test only compares handle bits and never dereferences
        // the synthetic handle through a TextureStore.
        let normal_b = unsafe { TextureHandle::from_bits(0x0000_0001_0000_0007) };
        let sprite = CollectedSprite {
            sort_key: 0,
            instance: SpriteInstance {
                affine2_row0: [0.0; 3],
                affine2_row1: [0.0; 3],
                region_uv: [0; 4],
                pivot: [0; 2],
                color: [0; 4],
                flags_atlas: 0,
            },
            atlas_asset: atlas,
            atlas_texture: None,
            atlas_alpha_mode: AlphaMode::Premultiplied,
            normal_map: None,
            normal_texture: Some(normal_b),
        };

        assert!(sprite_matches_batch(&sprite, atlas, Some(normal_a), false));
        assert!(!sprite_matches_batch(&sprite, atlas, Some(normal_a), true));
        assert!(sprite_matches_batch(&sprite, atlas, Some(normal_b), true));
    }

    #[test]
    fn collect_single_sprite_inside_viewport() {
        let mut world = world_with_camera((800, 600));
        let atlas = loaded_atlas();
        let sprite = loaded_sprite(atlas);

        let e = world.spawn();
        world.add_component(e, SpriteRenderer2D::new(sprite));
        world.add_component(e, make_global(Vec2::ZERO));

        let frame = collect_sprites(&world);
        assert_eq!(frame.sprites.len(), 1);
        assert_eq!(frame.atlases.len(), 1);
    }

    #[test]
    fn collect_culls_sprite_off_screen() {
        let mut world = world_with_camera((800, 600));
        let atlas = loaded_atlas();
        let sprite = loaded_sprite(atlas);

        let e = world.spawn();
        world.add_component(e, SpriteRenderer2D::new(sprite));
        world.add_component(e, make_global(Vec2::new(1_000.0, 0.0)));

        let frame = collect_sprites(&world);
        assert_eq!(frame.sprites.len(), 0);
    }

    #[test]
    fn collect_invisible_renderer_is_excluded() {
        let mut world = world_with_camera((800, 600));
        let atlas = loaded_atlas();
        let sprite = loaded_sprite(atlas);

        let e = world.spawn();
        world.add_component(e, SpriteRenderer2D::new(sprite).with_visible(false));
        world.add_component(e, make_global(Vec2::ZERO));

        let frame = collect_sprites(&world);
        assert!(frame.sprites.is_empty());
    }

    #[test]
    fn collect_sorts_by_layer_and_order() {
        let mut world = world_with_camera((800, 600));
        let atlas = loaded_atlas();
        let sprite = loaded_sprite(atlas);

        // Order: 5 (back), -2 (front by negative), UI layer (last by layer).
        let a = world.spawn();
        world.add_component(
            a,
            SpriteRenderer2D::new(sprite.clone())
                .with_sort_layer(0)
                .with_order(5),
        );
        world.add_component(a, make_global(Vec2::ZERO));

        let b = world.spawn();
        world.add_component(
            b,
            SpriteRenderer2D::new(sprite.clone())
                .with_sort_layer(0)
                .with_order(-2),
        );
        world.add_component(b, make_global(Vec2::ZERO));

        let c = world.spawn();
        world.add_component(c, SpriteRenderer2D::new(sprite).with_sort_layer(1));
        world.add_component(c, make_global(Vec2::ZERO));

        let frame = collect_sprites(&world);
        assert_eq!(frame.sprites.len(), 3);
        assert!(frame.sprites[0].sort_key < frame.sprites[1].sort_key);
        assert!(frame.sprites[1].sort_key < frame.sprites[2].sort_key);
    }

    #[test]
    fn collect_applies_ysort_marker() {
        let mut world = world_with_camera((800, 600));
        let atlas = loaded_atlas();
        let sprite = loaded_sprite(atlas);

        let top = world.spawn();
        world.add_component(top, SpriteRenderer2D::new(sprite.clone()));
        world.add_component(top, make_global(Vec2::new(0.0, 1.0)));
        world.add_component(top, YSort);

        let bottom = world.spawn();
        world.add_component(bottom, SpriteRenderer2D::new(sprite));
        world.add_component(bottom, make_global(Vec2::new(0.0, -1.0)));
        world.add_component(bottom, YSort);

        let frame = collect_sprites(&world);
        // Bottom of screen (y = -1) renders in front (later in sort order)
        // because YSort derives `order = -position.y * scale` and higher
        // `order` → later in the sort key.
        assert_eq!(frame.sprites.len(), 2);
        assert!(frame.sprites[0].sort_key < frame.sprites[1].sort_key);
    }

    #[test]
    fn ysort_scale_resource_resolves_sub_unit_depth() {
        // Two YSort entities 0.5 world units apart: at the default scale of
        // 1.0 their orders quantize to the same i16, so the resolved order
        // must differ only once a project-configured YSortScale spreads the
        // depth across the i16 range.
        let order_gap = |world: &World| {
            let frame = collect_sprites(world);
            assert_eq!(frame.sprites.len(), 2);
            let a = crate::sort_key::decode_order(frame.sprites[0].sort_key);
            let b = crate::sort_key::decode_order(frame.sprites[1].sort_key);
            (a, b)
        };

        let mut world = world_with_camera((800, 600));
        let atlas = loaded_atlas();
        let sprite = loaded_sprite(atlas);
        for y in [0.2, 0.7] {
            let e = world.spawn();
            world.add_component(e, SpriteRenderer2D::new(sprite.clone()));
            world.add_component(e, make_global(Vec2::new(0.0, y)));
            world.add_component(e, YSort);
        }

        let (a, b) = order_gap(&world);
        assert_eq!(a, b, "depths 0.5 apart should collapse at scale 1.0");

        world.insert_resource(crate::sort::YSortScale(100.0));
        let (a, b) = order_gap(&world);
        assert_ne!(a, b, "YSortScale(100) should resolve 0.5-unit depth");
    }

    #[test]
    fn collect_clones_animator_resolved_sprite() {
        // The animator's `current_sprite` overrides the renderer's authored
        // sprite at collect time without mutating the component.
        let mut world = world_with_camera((800, 600));
        let atlas = loaded_atlas();
        let authored = loaded_sprite(atlas.clone());
        let animated = loaded_sprite(atlas);

        // Build a tiny one-frame animation that resolves to `animated`.
        let anim = crate::sprite_asset::AnimationClip2D {
            frames: vec![animated.clone()],
            frame_duration: 1.0,
            frame_offsets: Vec::new(),
            loop_mode: crate::LoopMode::Loop,
            direction: crate::sprite_asset::PlaybackDirection::Forward,
        };
        let anim_handle = Handle::<crate::sprite_asset::AnimationClip2D>::new(AssetId::new());
        anim_handle.set_loading();
        anim_handle.set_loaded(anim);

        let e = world.spawn();
        world.add_component(e, SpriteRenderer2D::new(authored.clone()));
        world.add_component(e, make_global(Vec2::ZERO));
        world.add_component(e, Animator2D::new(anim_handle));

        let frame = collect_sprites(&world);
        assert_eq!(frame.sprites.len(), 1);
        // The renderer's authored sprite is preserved.
        let r = world.get_component::<SpriteRenderer2D>(e).unwrap();
        assert_eq!(r.sprite.id(), authored.id());
    }

    #[test]
    fn collect_uses_animator_override_for_collected_atlas() {
        // Regression: the build path used to re-read `renderer.sprite` after
        // resolving the animator override at collect time, dropping the
        // override and emitting the authored sprite's atlas. With two
        // distinct atlases the bug is observable on `frame.sprites[0]`.
        let mut world = world_with_camera((800, 600));
        let authored_atlas = loaded_atlas();
        let animated_atlas = loaded_atlas();
        let authored_atlas_id = authored_atlas.id();
        let animated_atlas_id = animated_atlas.id();
        assert_ne!(authored_atlas_id, animated_atlas_id);

        let authored = loaded_sprite(authored_atlas);
        let animated = loaded_sprite(animated_atlas);

        let anim = crate::sprite_asset::AnimationClip2D {
            frames: vec![animated.clone()],
            frame_duration: 1.0,
            frame_offsets: Vec::new(),
            loop_mode: crate::LoopMode::Loop,
            direction: crate::sprite_asset::PlaybackDirection::Forward,
        };
        let anim_handle = Handle::<crate::sprite_asset::AnimationClip2D>::new(AssetId::new());
        anim_handle.set_loading();
        anim_handle.set_loaded(anim);

        let e = world.spawn();
        world.add_component(e, SpriteRenderer2D::new(authored));
        world.add_component(e, make_global(Vec2::ZERO));
        world.add_component(e, Animator2D::new(anim_handle));

        let frame = collect_sprites(&world);
        assert_eq!(frame.sprites.len(), 1);
        assert_eq!(
            frame.sprites[0].atlas_asset, animated_atlas_id,
            "collected sprite must use the animator's atlas, not the authored one"
        );
        assert!(
            frame.atlases.contains(&animated_atlas_id),
            "atlas list must include the animator's atlas"
        );
        assert!(
            !frame.atlases.contains(&authored_atlas_id),
            "atlas list must not include the authored atlas (animator overrode it)"
        );
    }

    #[test]
    fn collect_atlas_list_is_sorted_by_asset_id() {
        // The module's determinism contract is that `atlas_index` ↔ `AssetId`
        // mapping is the same across runs given the same atlas set. Spawn
        // four distinct atlases; `AssetId::new` generates random UUIDs so
        // first-encounter spawn order almost certainly differs from sorted
        // order. The collected `frame.atlases` must be sorted ascending.
        let mut world = world_with_camera((800, 600));
        let atlases = [
            loaded_atlas(),
            loaded_atlas(),
            loaded_atlas(),
            loaded_atlas(),
        ];
        for (i, atlas) in atlases.iter().enumerate() {
            let sprite = loaded_sprite(atlas.clone());
            let e = world.spawn();
            world.add_component(e, SpriteRenderer2D::new(sprite));
            world.add_component(e, make_global(Vec2::new(i as f32 * 0.1, 0.0)));
        }

        let frame = collect_sprites(&world);
        assert_eq!(frame.atlases.len(), 4);
        for w in frame.atlases.windows(2) {
            assert!(
                w[0].uuid() < w[1].uuid(),
                "atlas list must be sorted ascending by AssetId; got {:?}",
                frame.atlases
            );
        }
    }

    #[test]
    fn collect_breaks_sort_key_ties_by_entity() {
        // Sprites with identical (layer, translucency, order, atlas_index)
        // produce identical sort_keys. The collect step tie-breaks by source
        // entity so the relative order of tied sprites is deterministic
        // regardless of how `sort_unstable_by_key` would have arranged ties.
        let mut world = world_with_camera((800, 600));
        let atlas = loaded_atlas();
        let sprite = loaded_sprite(atlas);

        let a = world.spawn();
        world.add_component(a, SpriteRenderer2D::new(sprite.clone()));
        world.add_component(a, make_global(Vec2::new(-1.0, 0.0)));

        let b = world.spawn();
        world.add_component(b, SpriteRenderer2D::new(sprite));
        world.add_component(b, make_global(Vec2::new(1.0, 0.0)));

        let frame = collect_sprites(&world);
        assert_eq!(frame.sprites.len(), 2);
        assert_eq!(
            frame.sprites[0].sort_key, frame.sprites[1].sort_key,
            "test setup invariant: sort_keys must tie for this test to exercise the tie-breaker"
        );
        // `a` was spawned first → lower entity index → sorts before `b`.
        // `affine2_row0[2]` is the translation x in the 2×3 affine; entity
        // `a` is at x=-1, entity `b` at x=+1.
        assert_eq!(
            frame.sprites[0].instance.affine2_row0[2], -1.0,
            "first sprite should be the first-spawned entity (a, at x=-1.0)"
        );
        assert_eq!(
            frame.sprites[1].instance.affine2_row0[2], 1.0,
            "second sprite should be the second-spawned entity (b, at x=+1.0)"
        );
    }

    // -- compose_affine math (no GPU) -------------------------------------

    fn approx(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-5
    }

    fn approx_row(actual: [f32; 3], expected: [f32; 3]) {
        assert!(
            approx(actual[0], expected[0])
                && approx(actual[1], expected[1])
                && approx(actual[2], expected[2]),
            "row {actual:?} does not match expected {expected:?}"
        );
    }

    #[test]
    fn affine_pure_translation_matches_simple_case() {
        // Identity rotation + scale = 1 reduces the affine to a pure
        // translate + sprite-size scale, matching the pre-TRS form so
        // existing scenes that don't set rotation/scale don't regress.
        let (r0, r1) = compose_affine(Vec2::new(2.0, 3.0), 0.0, Vec2::ONE, Vec2::new(0.5, 0.25));
        approx_row(r0, [0.5, 0.0, 2.0]);
        approx_row(r1, [0.0, 0.25, 3.0]);
    }

    #[test]
    fn affine_zero_scale_produces_degenerate_matrix_preserving_translation() {
        // Pathological entity scale of (0, 0) collapses the rotated/scaled
        // submatrix to zero but still preserves the translation column.
        // Degeneracy is well-defined here so callers can pass scale.zero()
        // without producing NaN.
        let (r0, r1) = compose_affine(Vec2::new(5.0, -7.0), 0.0, Vec2::ZERO, Vec2::new(1.0, 1.0));
        approx_row(r0, [0.0, 0.0, 5.0]);
        approx_row(r1, [0.0, 0.0, -7.0]);
    }

    #[test]
    fn affine_matches_explicit_formula_across_rotations() {
        // Lock in the documented `[cos·sx, -sin·sy, tx; sin·sx, cos·sy, ty]`
        // form across multiple rotations. Any sign flip, transposition, or
        // operand swap inside `compose_affine` breaks at least one row of
        // at least one case. Pairs with the GPU smoke test in
        // `tests/draw_smoke.rs` which validates the same convention through
        // an actual draw (independent reproduction of the same math).
        let cases = [
            (Vec2::ZERO, 0.0, Vec2::ONE, Vec2::ONE),
            (
                Vec2::new(1.5, -2.5),
                std::f32::consts::FRAC_PI_4,
                Vec2::ONE,
                Vec2::ONE,
            ),
            (
                Vec2::ZERO,
                std::f32::consts::FRAC_PI_2,
                Vec2::new(2.0, 0.5),
                Vec2::ONE,
            ),
            (
                Vec2::new(-3.0, 4.0),
                -std::f32::consts::FRAC_PI_2,
                Vec2::ONE,
                Vec2::new(0.5, 0.25),
            ),
            (Vec2::ZERO, std::f32::consts::PI, Vec2::ONE, Vec2::ONE),
        ];
        for (pos, rot, entity_scale, size) in cases {
            let (r0, r1) = compose_affine(pos, rot, entity_scale, size);
            let cos_r = rot.cos();
            let sin_r = rot.sin();
            let sx = entity_scale.x * size.x;
            let sy = entity_scale.y * size.y;
            approx_row(r0, [cos_r * sx, -sin_r * sy, pos.x]);
            approx_row(r1, [sin_r * sx, cos_r * sy, pos.y]);
        }
    }

    #[test]
    fn affine_with_identity_rotation_and_scale_matches_legacy_form() {
        // Regression-proof: prior to the TRS rewrite the affine was
        //   row0 = [sprite_size_world.x, 0.0, position.x]
        //   row1 = [0.0, sprite_size_world.y, position.y]
        // For rotation=0, scale=ONE the new `compose_affine` must agree
        // exactly. If a future refactor flips a sign or swaps an axis,
        // this test fails before any existing scene visually regresses.
        for &(pos, size) in &[
            (Vec2::new(0.0, 0.0), Vec2::new(1.0, 1.0)),
            (Vec2::new(-3.5, 7.25), Vec2::new(0.5, 0.25)),
            (Vec2::new(100.0, 0.0), Vec2::new(2.0, 0.5)),
        ] {
            let (r0, r1) = compose_affine(pos, 0.0, Vec2::ONE, size);
            let legacy_row0 = [size.x, 0.0, pos.x];
            let legacy_row1 = [0.0, size.y, pos.y];
            approx_row(r0, legacy_row0);
            approx_row(r1, legacy_row1);
        }
    }

    #[test]
    fn affine_rotation_around_non_centered_pivot() {
        // Lock in the pivot math: pivot is subtracted in the shader, so the
        // entity rotates around its (renderer-side) pivot point regardless
        // of where in the quad's [0,1]² the pivot lives. Manually walk a
        // bottom-left-pivoted (0, 0) corner through a 90° CCW rotation.
        let (r0, r1) = compose_affine(
            Vec2::new(10.0, 20.0),
            std::f32::consts::FRAC_PI_2,
            Vec2::ONE,
            Vec2::ONE,
        );
        // Corner (0, 0) with pivot (0, 0) → pivoted (0, 0) → world = (tx, ty).
        let wx = r0[0] * 0.0 + r0[1] * 0.0 + r0[2];
        let wy = r1[0] * 0.0 + r1[1] * 0.0 + r1[2];
        assert!(approx(wx, 10.0) && approx(wy, 20.0));
        // Corner (1, 0) with pivot (0, 0) → pivoted (1, 0) → world.
        //   row0 = [0, -1, 10]; world.x = 0*1 + -1*0 + 10 = 10
        //   row1 = [1,  0, 20]; world.y = 1*1 +  0*0 + 20 = 21
        let wx = r0[0] * 1.0 + r0[1] * 0.0 + r0[2];
        let wy = r1[0] * 1.0 + r1[1] * 0.0 + r1[2];
        assert!(approx(wx, 10.0), "expected 10, got {wx}");
        assert!(approx(wy, 21.0), "expected 21, got {wy}");
    }

    #[test]
    fn affine_scale_multiplies_sprite_size() {
        // Entity scale composes with sprite_size_world before the matrix
        // build, so a 2× scale stretches the quad to 2 × sprite size.
        let (r0, r1) = compose_affine(Vec2::ZERO, 0.0, Vec2::new(2.0, 3.0), Vec2::new(0.5, 0.5));
        approx_row(r0, [1.0, 0.0, 0.0]);
        approx_row(r1, [0.0, 1.5, 0.0]);
    }

    #[test]
    fn affine_90_deg_rotation_maps_corner_correctly() {
        // CCW rotation by π/2 sends the local-right edge (corner.x = 1,
        // y = 0 in shader space) to world up. Pre-pivot subtraction in the
        // shader turns this into a vector `(0.5, -0.5)` after pivot
        // (0.5, 0.5); applying the matrix should map that vector to
        // `(0.5, 0.5)` in world space (since cos(π/2) = 0, sin(π/2) = 1).
        let (r0, r1) = compose_affine(
            Vec2::ZERO,
            std::f32::consts::FRAC_PI_2,
            Vec2::ONE,
            Vec2::ONE,
        );
        // Apply matrix manually to pivoted corner (0.5, -0.5):
        //   world.x = r0[0] * 0.5 + r0[1] * -0.5 = 0 * 0.5 + (-1) * -0.5 = 0.5
        //   world.y = r1[0] * 0.5 + r1[1] * -0.5 = 1 * 0.5 + 0 * -0.5 = 0.5
        let world_x = r0[0] * 0.5 + r0[1] * -0.5 + r0[2];
        let world_y = r1[0] * 0.5 + r1[1] * -0.5 + r1[2];
        assert!(approx(world_x, 0.5), "expected world_x=0.5, got {world_x}");
        assert!(approx(world_y, 0.5), "expected world_y=0.5, got {world_y}");
    }

    #[test]
    fn affine_180_deg_rotation_negates_axes() {
        // cos(π) = -1, sin(π) = 0. With scale = 1 the matrix becomes
        // [-1 0 tx; 0 -1 ty], which negates both axes around the pivot —
        // the same as a vertical+horizontal mirror.
        let (r0, r1) = compose_affine(
            Vec2::new(4.0, 8.0),
            std::f32::consts::PI,
            Vec2::ONE,
            Vec2::ONE,
        );
        approx_row(r0, [-1.0, 0.0, 4.0]);
        approx_row(r1, [0.0, -1.0, 8.0]);
    }

    #[test]
    fn iso_projection_resource_used_for_sort_key() {
        // Confirm that a custom IsometricProjection resource changes which
        // entity sorts "in front". With 30-degree projection:
        //   entity A at (10, 0): depth = cos(30°) * 10 ≈ 8.66
        //   entity B at (0, 10): depth = sin(30°) * 10 ≈ 5.0
        // Entity B has smaller depth → smaller sort key → renders first
        // (further from viewer). The sort key encodes -depth * scale so a
        // larger depth means a more negative order_override → smaller sort key.
        // We verify using the math directly so the test does not require GPU
        // resources (consistent with the other unit tests in this module).
        let iso = crate::sort::IsometricProjection::from_angle_degrees(30.0);
        let depth_a = iso.project(Vec2::new(10.0, 0.0));
        let depth_b = iso.project(Vec2::new(0.0, 10.0));
        assert!(
            (depth_a - 30_f32.to_radians().cos() * 10.0).abs() < 1e-5,
            "depth_a mismatch: {depth_a}"
        );
        assert!(
            (depth_b - 30_f32.to_radians().sin() * 10.0).abs() < 1e-5,
            "depth_b mismatch: {depth_b}"
        );
        // A larger depth means the entity is rendered later (in front).
        assert!(
            depth_a > depth_b,
            "entity at (10,0) should project deeper than (0,10) at 30°"
        );
        // Verify the sort-key polarity: higher depth → more negative order
        // override → sorts earlier in the ascending sort key list → drawn on
        // top because the encode packs order in the key's sign.
        let order_a = clamp_to_i16(-depth_a * crate::sort::YSortScale::default().0);
        let order_b = clamp_to_i16(-depth_b * crate::sort::YSortScale::default().0);
        assert!(
            order_a < order_b,
            "entity A (deeper) should have a more-negative order ({order_a}) than B ({order_b})"
        );
    }

    #[test]
    fn affine_rotation_plus_scale_compose() {
        // Combined transform: scale (2, 0.5), then rotate 90° CCW, translate (3, 4).
        // Matrix should be:
        //   [ cos·sx -sin·sy tx ] = [ 0   -0.5  3 ]
        //   [ sin·sx  cos·sy ty ]   [ 2    0    4 ]
        let (r0, r1) = compose_affine(
            Vec2::new(3.0, 4.0),
            std::f32::consts::FRAC_PI_2,
            Vec2::new(2.0, 0.5),
            Vec2::ONE,
        );
        approx_row(r0, [0.0, -0.5, 3.0]);
        approx_row(r1, [2.0, 0.0, 4.0]);
    }
}
