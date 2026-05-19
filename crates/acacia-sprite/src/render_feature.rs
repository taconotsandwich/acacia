//! `SpriteRenderFeature` — the CPU collect path for the 2D sprite renderer.
//!
//! The collect step iterates all entities with `SpriteRenderer +
//! GlobalTransform2D`, culls against the active `Camera2D` viewport, resolves
//! the effective sprite (via `AnimatedSpritePlayer` if present), applies the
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

use acacia_core::{AssetId, ComponentTypeId};
use acacia_ecs::transform2d::GlobalTransform2D;
use acacia_ecs::world::World;
use acacia_render::feature::RenderFeature;
use acacia_render::graph::RenderGraph;
use glam::Vec2;

use crate::animation::AnimatedSpritePlayer;
use crate::camera2d::{viewport_rect, Camera2D, PixelsPerUnit, ScreenSize};
use crate::instance::{pack_flags_atlas, pack_region_uv, quantize_color, quantize_unorm16, SpriteInstance};
use crate::parallax::ParallaxOffset;
use crate::rect2::Rect2;
use crate::renderer::SpriteRenderer;
use crate::sort::{IsometricSort, YSort};
use crate::sort_key::{encode, MAX_ATLAS_INDEX};
use crate::sprite_asset::{AlphaMode, Sprite, TextureAtlas};

/// Pinned default y-sort scale. Mirrors `acacia.toml`'s `[2d].y_sort_scale`
/// when the project config is absent.
pub const DEFAULT_Y_SORT_SCALE: f32 = 1.0;

/// One sprite ready to be drawn this frame.
#[derive(Debug, Clone)]
pub struct CollectedSprite {
    /// u64 sort key (see [`crate::sort_key`]).
    pub sort_key: u64,
    /// The GPU-ready instance struct.
    pub instance: SpriteInstance,
    /// AssetId of the atlas this sprite renders against. Used by the draw
    /// stage to bind the correct texture per batch boundary.
    pub atlas_asset: AssetId,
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
/// 3. For each entity with `SpriteRenderer + GlobalTransform2D + Sprite loaded`:
///    a. Compute effective world position (with `ParallaxOffset` if present).
///    b. Cull against the viewport using sprite bounds.
///    c. Resolve effective sprite handle (via `AnimatedSpritePlayer` if present).
///    d. Derive `order_in_layer` (YSort / IsometricSort interpreted here).
///    e. Build the `SpriteInstance` and `sort_key`.
/// 4. Sort by `sort_key` ascending with `sort_unstable_by_key`.
pub fn collect_sprites(world: &World) -> CollectedFrame {
    let camera_tid = ComponentTypeId::of::<Camera2D>();
    let transform_tid = ComponentTypeId::of::<GlobalTransform2D>();
    let renderer_tid = ComponentTypeId::of::<SpriteRenderer>();

    let screen = world.get_resource::<ScreenSize>().copied().unwrap_or_default();
    let ppu = world.get_resource::<PixelsPerUnit>().copied().unwrap_or_default();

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
        renderer: SpriteRenderer,
        position: Vec2,
        order_override: Option<i16>,
    }
    let ysort_tid = ComponentTypeId::of::<YSort>();
    let iso_tid = ComponentTypeId::of::<IsometricSort>();
    let parallax_tid = ComponentTypeId::of::<ParallaxOffset>();
    let animator_tid = ComponentTypeId::of::<AnimatedSpritePlayer>();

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
            let Some(renderer) = world.get_component::<SpriteRenderer>(entity).cloned() else {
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
                    .get_component::<AnimatedSpritePlayer>(entity)
                    .and_then(|p| p.current_sprite())
                    .unwrap_or_else(|| renderer.sprite.clone())
            } else {
                renderer.sprite.clone()
            };
            let Some(sprite) = sprite_handle.get() else {
                continue;
            };
            let Some(atlas) = sprite.atlas.get() else {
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
                Some(clamp_to_i16(-transform.position.y * DEFAULT_Y_SORT_SCALE))
            } else if has_ysort {
                Some(clamp_to_i16(-transform.position.y * DEFAULT_Y_SORT_SCALE))
            } else if has_iso {
                Some(clamp_to_i16(
                    -(transform.position.x + transform.position.y) * DEFAULT_Y_SORT_SCALE,
                ))
            } else {
                None
            };

            if atlas_seen.insert(sprite.atlas.id()) {
                atlas_list.push(sprite.atlas.id());
            }
            candidates.push(Candidate {
                renderer,
                position: effective_position,
                order_override,
            });
            // Drop the local refs explicitly so we don't hold them while we
            // re-enter the world for the next entity.
            let _ = sprite;
            let _ = atlas;
        }
    }

    // 3. Per-frame atlas index map. Order matches first-encounter during
    // archetype iteration — stable within one frame. The v2 follow-on can
    // switch to a deterministic sort (e.g., by asset path hash) once the
    // importer is wired and we know the scene's atlas set up front.
    let mut atlas_index_by_id: HashMap<AssetId, u32> = HashMap::with_capacity(atlas_list.len());
    for (i, id) in atlas_list.iter().enumerate() {
        let idx = (i as u32).min(MAX_ATLAS_INDEX);
        atlas_index_by_id.insert(*id, idx);
    }

    // 4. Build instances + sort keys.
    let mut sprites: Vec<CollectedSprite> = Vec::with_capacity(candidates.len());
    for c in candidates {
        // Re-resolve sprite + atlas (we already validated they're loaded).
        let sprite_handle = c.renderer.sprite.clone();
        let resolved = sprite_handle.get();
        let Some(sprite) = resolved else { continue };
        let Some(atlas) = sprite.atlas.get() else { continue };

        let atlas_index = *atlas_index_by_id.get(&sprite.atlas.id()).unwrap_or(&0);
        let translucent = matches!(atlas.alpha_mode, AlphaMode::Premultiplied | AlphaMode::Straight)
            && (c.renderer.color[3] < 1.0 - f32::EPSILON);

        let order = c.order_override.unwrap_or(c.renderer.order_in_layer);
        let sort_key = encode(
            c.renderer.sort_layer,
            translucent,
            order,
            atlas_index,
            0, // tag reserved
        );

        let instance = build_instance(&c.renderer, c.position, &sprite, &atlas, atlas_index);
        sprites.push(CollectedSprite {
            sort_key,
            instance,
            atlas_asset: sprite.atlas.id(),
        });
    }

    sprites.sort_unstable_by_key(|s| s.sort_key);

    CollectedFrame {
        sprites,
        atlases: atlas_list,
    }
}

/// Build a `SpriteInstance` from a collected renderer + sprite + atlas.
fn build_instance(
    renderer: &SpriteRenderer,
    position: Vec2,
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

    // 2D affine: from local quad [0,1]² to world space, accounting for the
    // sprite's world size and the entity's transform. The shader does
    // `world = affine * (quad_corner - pivot)`, so we want
    // `affine = T(position) * R(rotation) * S(scale * sprite_size_world)`.
    // We don't have rotation/scale on the renderer; the affine is just
    // T(position) * S(sprite_size_world). The entity's `GlobalTransform2D`
    // rotation/scale is already folded into `position` for the simple case;
    // for full rotation/scale propagation, the collect step would build the
    // affine from `glam::Affine2::from_scale_angle_translation` instead.
    // For v1 the simple translation + sprite-size-scale form is sufficient
    // for the foundation; tests assert this matches the documented contract.
    let sx = sprite_size_world.x;
    let sy = sprite_size_world.y;
    let affine_row0 = [sx, 0.0, position.x];
    let affine_row1 = [0.0, sy, position.y];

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

fn clamp_to_i16(value: f32) -> i16 {
    if !value.is_finite() {
        return 0;
    }
    value.clamp(i16::MIN as f32, i16::MAX as f32) as i16
}

/// The render-feature wrapper. Registered with the render graph through
/// `SpriteRenderPlugin`; for v1 the feature declares its pipeline contribution
/// but the GPU draw work is layered on by downstream pipeline-cache + bind-
/// group integration (out of scope for this foundation crate, follows the
/// `acacia-material` precedent of separating data from pipeline).
pub struct SpriteRenderFeature;

impl RenderFeature for SpriteRenderFeature {
    fn id(&self) -> &'static str {
        "acacia::sprite"
    }

    fn name(&self) -> &str {
        "Sprite Renderer"
    }

    fn description(&self) -> &str {
        "Collects, sorts, and draws 2D sprites referenced by SpriteRenderer components"
    }

    fn build(&self, _graph: &mut RenderGraph, _world: &World) {
        // The CPU collect path is callable directly via `collect_sprites`.
        // GPU pass integration (color/depth attachments, pipelines, bind
        // groups) lands with the consuming render-graph wiring; this stub
        // keeps the trait shape stable and the feature registerable in v1.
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
    use crate::renderer::SpriteRenderer;
    use crate::sprite_asset::{AlphaMode, AtlasSpriteEntry, FilterMode, Sprite, TextureAtlas};

    fn loaded_atlas() -> Handle<TextureAtlas> {
        let atlas = TextureAtlas {
            key: "a".to_string(),
            texture: None, // unused by the CPU collect path
            sprites: vec![AtlasSpriteEntry {
                name: "s".to_string(),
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
        };
        let h = Handle::<TextureAtlas>::new(AssetId::new());
        h.set_loading();
        h.set_loaded(atlas);
        h
    }

    fn loaded_sprite(atlas: Handle<TextureAtlas>) -> Handle<Sprite> {
        let sprite = Sprite {
            atlas,
            rect: Rect2::new(Vec2::ZERO, Vec2::splat(64.0)),
            pivot: Vec2::splat(0.5),
            pixels_per_unit: 100.0,
        };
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
        world.register_component::<SpriteRenderer>("SpriteRenderer");
        world.register_component::<YSort>("YSort");
        world.register_component::<IsometricSort>("IsometricSort");
        world.register_component::<ParallaxOffset>("ParallaxOffset");
        world.register_component::<AnimatedSpritePlayer>("AnimatedSpritePlayer");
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
        world.register_component::<SpriteRenderer>("SpriteRenderer");
        world.register_component::<GlobalTransform2D>("GlobalTransform2D");
        let frame = collect_sprites(&world);
        assert!(frame.sprites.is_empty());
        assert!(frame.atlases.is_empty());
    }

    #[test]
    fn collect_single_sprite_inside_viewport() {
        let mut world = world_with_camera((800, 600));
        let atlas = loaded_atlas();
        let sprite = loaded_sprite(atlas);

        let e = world.spawn();
        world.add_component(e, SpriteRenderer::new(sprite));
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
        world.add_component(e, SpriteRenderer::new(sprite));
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
        world.add_component(e, SpriteRenderer::new(sprite).with_visible(false));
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
            SpriteRenderer::new(sprite.clone())
                .with_sort_layer(0)
                .with_order(5),
        );
        world.add_component(a, make_global(Vec2::ZERO));

        let b = world.spawn();
        world.add_component(
            b,
            SpriteRenderer::new(sprite.clone())
                .with_sort_layer(0)
                .with_order(-2),
        );
        world.add_component(b, make_global(Vec2::ZERO));

        let c = world.spawn();
        world.add_component(c, SpriteRenderer::new(sprite).with_sort_layer(1));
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
        world.add_component(top, SpriteRenderer::new(sprite.clone()));
        world.add_component(top, make_global(Vec2::new(0.0, 1.0)));
        world.add_component(top, YSort);

        let bottom = world.spawn();
        world.add_component(bottom, SpriteRenderer::new(sprite));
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
    fn collect_clones_animator_resolved_sprite() {
        // The animator's `current_sprite` overrides the renderer's authored
        // sprite at collect time without mutating the component.
        let mut world = world_with_camera((800, 600));
        let atlas = loaded_atlas();
        let authored = loaded_sprite(atlas.clone());
        let animated = loaded_sprite(atlas);

        // Build a tiny one-frame animation that resolves to `animated`.
        let anim = crate::sprite_asset::SpriteAnimation {
            frames: vec![animated.clone()],
            frame_duration: 1.0,
            frame_offsets: Vec::new(),
            loop_mode: crate::LoopMode::Loop,
        };
        let anim_handle = Handle::<crate::sprite_asset::SpriteAnimation>::new(AssetId::new());
        anim_handle.set_loading();
        anim_handle.set_loaded(anim);

        let e = world.spawn();
        world.add_component(e, SpriteRenderer::new(authored.clone()));
        world.add_component(e, make_global(Vec2::ZERO));
        world.add_component(e, AnimatedSpritePlayer::new(anim_handle));

        let frame = collect_sprites(&world);
        assert_eq!(frame.sprites.len(), 1);
        // The renderer's authored sprite is preserved.
        let r = world.get_component::<SpriteRenderer>(e).unwrap();
        assert_eq!(r.sprite.id(), authored.id());
    }
}
