//! `PreRender`-phase systems + resources that prepare per-frame GPU state
//! the sprite render feature consumes during the actual draw.
//!
//! Pipeline:
//! 1. `prepare_sprite_frame_system` runs `collect_sprites(world)` to produce
//!    a sorted `CollectedFrame`, then uploads the instance data to
//!    `SpriteInstanceBuffer` (growing the buffer if needed) and stores the
//!    collected frame in `SpritePreparedFrame` for the render feature to
//!    iterate during execute.
//! 2. The render feature reads `SpritePreparedFrame` + `SpriteInstanceBuffer`
//!    + `SpriteRenderResources` + `SpriteViewBuffer` and emits draw calls.
//!
//! Atlas `wgpu::BindGroup`s are cached by `SpriteRenderResources`; this system
//! only prepares frame-local draw data and atlas metadata.

use std::collections::HashMap;

use acacia_core::{AssetId, Resource};
use acacia_ecs::world::World;
use acacia_gpu::{GpuDevice, TextureHandle};
use bytemuck::cast_slice;

use crate::instance::SpriteInstance;
use crate::render_feature::{
    collect_sprites_into, CollectedFrame, CollectedSprite, SpriteCollectScratch,
};
use crate::render_resources::SpriteRenderResources;
use crate::sprite_asset::AlphaMode;

/// `AssetId(Image) → TextureHandle` map for sprite normal-map images that
/// already have a GPU texture allocated.
///
/// Populated by `upload_sprite_atlas_textures_system` as it walks rendered
/// sprites, and directly by tests/tooling that drive the lit pass without a
/// real importer. The frame-prep step consults this map to convert each
/// sprite's authored `normal_map` `Handle<Image>` into the GPU
/// `TextureHandle` the render feature binds.
///
/// Absent entries are not an error — the render feature falls back to the
/// 1×1 neutral default normal stored on `SpriteRenderResources`.
#[derive(Default, Debug, Clone)]
pub struct SpriteNormalMapBindings {
    /// Asset-id-keyed map; the asset id is read from the sprite's
    /// `normal_map: Handle<Image>` handle.
    pub map: HashMap<AssetId, TextureHandle>,
}

impl Resource for SpriteNormalMapBindings {}

impl SpriteNormalMapBindings {
    pub fn new() -> Self {
        Self {
            map: HashMap::new(),
        }
    }

    pub fn insert(&mut self, image_id: AssetId, texture: TextureHandle) {
        self.map.insert(image_id, texture);
    }

    pub fn get(&self, image_id: AssetId) -> Option<TextureHandle> {
        self.map.get(&image_id).copied()
    }
}

/// GPU vertex buffer holding this frame's `SpriteInstance` data. Grown on
/// demand; never shrunk (sprite counts in real scenes are stable in the
/// long run).
pub struct SpriteInstanceBuffer {
    /// `wgpu::Buffer` with usage `VERTEX | COPY_DST`. `None` until first
    /// frame with any sprites.
    buffer: Option<wgpu::Buffer>,
    /// Capacity in **`SpriteInstance` records**, not bytes.
    capacity: usize,
    /// How many records were written this frame (lower bound for draw calls).
    written: usize,
    uploaded_bytes: Vec<u8>,
}

impl Resource for SpriteInstanceBuffer {}

#[cfg(target_arch = "wasm32")]
unsafe impl Send for SpriteInstanceBuffer {}

#[cfg(target_arch = "wasm32")]
unsafe impl Sync for SpriteInstanceBuffer {}

impl Default for SpriteInstanceBuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl SpriteInstanceBuffer {
    pub fn new() -> Self {
        Self {
            buffer: None,
            capacity: 0,
            written: 0,
            uploaded_bytes: Vec::new(),
        }
    }

    /// Construct an instance buffer wrapping a pre-uploaded `wgpu::Buffer`.
    ///
    /// The caller guarantees: (1) `buffer` was created with usage
    /// `VERTEX | COPY_DST`; (2) it contains at least `written` valid
    /// `SpriteInstance` records starting at byte offset 0; (3) `capacity`
    /// is the total record count the buffer can hold. Used by integration
    /// tests and by downstream consumers that drive sprite rendering
    /// outside the production `prepare_sprite_frame_system`.
    pub fn from_buffer(buffer: wgpu::Buffer, capacity: usize, written: usize) -> Self {
        Self {
            buffer: Some(buffer),
            capacity,
            written,
            uploaded_bytes: Vec::new(),
        }
    }

    /// The underlying GPU buffer, or `None` if no sprite has ever been
    /// uploaded.
    pub fn buffer(&self) -> Option<&wgpu::Buffer> {
        self.buffer.as_ref()
    }

    /// Capacity in `SpriteInstance` records.
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Records written this frame.
    pub fn written(&self) -> usize {
        self.written
    }

    /// Pure-math capacity-growth: returns the new capacity for `required`
    /// instances, using power-of-two growth starting at 64. Exposed for
    /// testing the math without touching wgpu.
    pub fn next_capacity(current: usize, required: usize) -> usize {
        let mut new_capacity = current.max(64);
        while new_capacity < required {
            new_capacity *= 2;
        }
        new_capacity
    }

    fn upload_payload_changed(&mut self, bytes: &[u8]) -> bool {
        if self.uploaded_bytes.as_slice() == bytes {
            return false;
        }
        self.uploaded_bytes.clear();
        self.uploaded_bytes.extend_from_slice(bytes);
        true
    }
}

/// Per-frame view of the collected sprites + atlas-binding metadata, written
/// by `prepare_sprite_frame_system` and read by the render feature's
/// execute closure.
#[derive(Default)]
pub struct SpritePreparedFrame {
    pub sprites: Vec<CollectedSprite>,
    /// Indexed by `atlas_index` from the sort key. Each entry pre-resolves
    /// the GPU texture handle + alpha mode so the execute closure doesn't
    /// have to re-walk assets.
    pub atlases: Vec<PreparedAtlas>,
}

impl Resource for SpritePreparedFrame {}

pub struct PreparedAtlas {
    pub asset_id: AssetId,
    pub texture: TextureHandle,
    pub alpha_mode: AlphaMode,
    /// Resolved GPU normal-map texture for sprites sharing this color atlas.
    /// `None` means "use the renderer's default neutral 1×1 normal map"; this
    /// happens when no sprite within the batch has a `normal_map` set, or
    /// when the normal map's GPU upload hasn't completed yet.
    /// The render feature also carries a per-sprite resolved normal texture
    /// and splits lit batches by `(atlas, normal_texture)`, so this atlas-level
    /// value is only a compatibility fallback for older test setup paths.
    pub normal_texture: Option<TextureHandle>,
}

struct PreparedAtlasMeta {
    texture: TextureHandle,
    alpha_mode: AlphaMode,
    normal_texture: Option<TextureHandle>,
}

#[derive(Default)]
struct SpriteFramePrepScratch {
    collected: CollectedFrame,
    collect_scratch: SpriteCollectScratch,
    instances: Vec<SpriteInstance>,
    prepared_atlases: Vec<PreparedAtlas>,
    atlas_metadata: HashMap<AssetId, PreparedAtlasMeta>,
}

impl Resource for SpriteFramePrepScratch {}

/// `PreRender` exclusive system: collect sprites, upload instance data,
/// resolve atlas GPU handles. Stores results in `SpritePreparedFrame` and
/// `SpriteInstanceBuffer` for the render feature to consume.
///
/// No-ops when `GpuDevice` or `SpriteRenderResources` is missing (headless
/// builds, or before lazy init in EarlyUpdate runs). The render feature
/// independently checks for the prepared resources and skips drawing when
/// they're absent.
pub fn prepare_sprite_frame_system(world: &mut World) {
    if world.get_resource::<GpuDevice>().is_none() {
        return;
    }
    if world.get_resource::<SpriteRenderResources>().is_none() {
        return;
    }

    let mut scratch = world
        .remove_resource::<SpriteFramePrepScratch>()
        .unwrap_or_default();

    // Phase 1: collect sprites (CPU-side; reads world immutably).
    collect_sprites_into(world, &mut scratch.collected, &mut scratch.collect_scratch);
    let normal_bindings = world.get_resource::<SpriteNormalMapBindings>();
    resolve_sprite_normal_textures(&mut scratch.collected.sprites, normal_bindings);
    scratch.instances.clear();
    scratch
        .instances
        .extend(scratch.collected.sprites.iter().map(|s| s.instance));
    build_prepared_atlases_into(
        &scratch.collected.sprites,
        &scratch.collected.atlases,
        normal_bindings,
        &mut scratch.prepared_atlases,
        &mut scratch.atlas_metadata,
    );

    // Phase 2: ensure both resources exist.
    if world.get_resource::<SpriteInstanceBuffer>().is_none() {
        world.insert_resource(SpriteInstanceBuffer::new());
    }
    if world.get_resource::<SpritePreparedFrame>().is_none() {
        world.insert_resource(SpritePreparedFrame::default());
    }

    // Phase 3: grow the GPU buffer if needed. Allocate inside a scope so the
    // immutable `GpuDevice` borrow is released before we re-borrow `world`
    // mutably to swap the buffer in.
    if !scratch.instances.is_empty() {
        let (need_resize, current_capacity) = match world.get_resource::<SpriteInstanceBuffer>() {
            Some(b) => (
                scratch.instances.len() > b.capacity() || b.buffer().is_none(),
                b.capacity(),
            ),
            None => (true, 0),
        };
        if need_resize {
            let new_capacity =
                SpriteInstanceBuffer::next_capacity(current_capacity, scratch.instances.len());
            let new_buffer = {
                let Some(gpu) = world.get_resource::<GpuDevice>() else {
                    return;
                };
                let size_bytes = (new_capacity * std::mem::size_of::<SpriteInstance>()) as u64;
                gpu.device().create_buffer(&wgpu::BufferDescriptor {
                    label: Some("acacia.render2d.instance_buffer"),
                    size: size_bytes,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                })
            };
            if let Some(buf) = world.get_resource_mut::<SpriteInstanceBuffer>() {
                buf.buffer = Some(new_buffer);
                buf.capacity = new_capacity;
                buf.uploaded_bytes.clear();
            }
        }
    }

    // Phase 4: queue-write the instance data (only needs &Buffer + &Queue).
    if !scratch.instances.is_empty() {
        let bytes = cast_slice(&scratch.instances);
        let should_upload = match world.get_resource_mut::<SpriteInstanceBuffer>() {
            Some(buffer_res) => buffer_res.upload_payload_changed(bytes),
            None => return,
        };
        if !should_upload {
            if let Some(buf) = world.get_resource_mut::<SpriteInstanceBuffer>() {
                buf.written = scratch.instances.len();
            }
            if let Some(frame) = world.get_resource_mut::<SpritePreparedFrame>() {
                std::mem::swap(&mut frame.sprites, &mut scratch.collected.sprites);
                std::mem::swap(&mut frame.atlases, &mut scratch.prepared_atlases);
            }
            world.insert_resource(scratch);
            return;
        }
        let (Some(gpu), Some(buffer_res)) = (
            world.get_resource::<GpuDevice>(),
            world.get_resource::<SpriteInstanceBuffer>(),
        ) else {
            return;
        };
        if let Some(buffer) = buffer_res.buffer() {
            gpu.queue().write_buffer(buffer, 0, bytes);
        }
    }

    // Phase 5: replace SpritePreparedFrame with this frame's data. Track
    // `written` regardless of whether instances was empty (so the render
    // feature can detect empty frames cleanly).
    if let Some(buf) = world.get_resource_mut::<SpriteInstanceBuffer>() {
        buf.written = scratch.instances.len();
    }
    if let Some(frame) = world.get_resource_mut::<SpritePreparedFrame>() {
        std::mem::swap(&mut frame.sprites, &mut scratch.collected.sprites);
        std::mem::swap(&mut frame.atlases, &mut scratch.prepared_atlases);
    }
    world.insert_resource(scratch);
}

/// Walk the sorted sprites and emit one `PreparedAtlas` per entry in
/// `atlas_list`, preserving frame.atlases ordering (which corresponds to
/// the sort key's `atlas_index` field). Sprites carry pre-resolved atlas
/// metadata (texture handle + alpha mode) from collect time, so this is
/// pure de-duplication — no entity walking.
///
/// Sprites with no GPU texture yet (atlas asset loaded but texture not
/// uploaded) are emitted with `texture = TextureHandle::PLACEHOLDER`; the
/// render feature treats the placeholder as "skip this batch" via
/// `TextureStore::view` returning `Err`.
///
/// `normal_texture` is resolved per-atlas from the **first** sprite in the
/// list that carries a loaded normal map for that atlas. Sprites without an
/// authored normal map don't contribute; the render feature falls back to
/// the sprite resources' default neutral normal in that case. See the
/// limitation noted on [`PreparedAtlas::normal_texture`].
fn build_prepared_atlases(
    sprites: &[CollectedSprite],
    atlas_list: &[AssetId],
    normal_bindings: Option<&SpriteNormalMapBindings>,
) -> Vec<PreparedAtlas> {
    let mut output = Vec::new();
    let mut metadata = HashMap::new();
    build_prepared_atlases_into(
        sprites,
        atlas_list,
        normal_bindings,
        &mut output,
        &mut metadata,
    );
    output
}

fn build_prepared_atlases_into(
    sprites: &[CollectedSprite],
    atlas_list: &[AssetId],
    normal_bindings: Option<&SpriteNormalMapBindings>,
    output: &mut Vec<PreparedAtlas>,
    metadata: &mut HashMap<AssetId, PreparedAtlasMeta>,
) {
    output.clear();
    metadata.clear();
    for sprite in sprites {
        let entry = metadata
            .entry(sprite.atlas_asset)
            .or_insert_with(|| PreparedAtlasMeta {
                texture: sprite.atlas_texture.unwrap_or(TextureHandle::PLACEHOLDER),
                alpha_mode: sprite.atlas_alpha_mode,
                normal_texture: None,
            });
        // First sprite within the atlas batch that has a resolved normal map
        // wins. Subsequent sprites in the same batch don't override even if
        // they author different normal maps — see PreparedAtlas comment.
        if entry.normal_texture.is_none() {
            entry.normal_texture = sprite.normal_texture.or_else(|| {
                let handle = sprite.normal_map.as_ref()?;
                let bindings = normal_bindings?;
                bindings.get(handle.id())
            });
        }
    }
    output.reserve(atlas_list.len().saturating_sub(output.capacity()));
    output.extend(atlas_list.iter().map(|id| {
        let entry = metadata.get(id);
        PreparedAtlas {
            asset_id: *id,
            texture: entry
                .map(|e| e.texture)
                .unwrap_or(TextureHandle::PLACEHOLDER),
            alpha_mode: entry
                .map(|e| e.alpha_mode)
                .unwrap_or(AlphaMode::Premultiplied),
            normal_texture: entry.and_then(|e| e.normal_texture),
        }
    }));
    metadata.clear();
}

fn resolve_sprite_normal_textures(
    sprites: &mut [CollectedSprite],
    normal_bindings: Option<&SpriteNormalMapBindings>,
) {
    for sprite in sprites {
        sprite.normal_texture = sprite
            .normal_map
            .as_ref()
            .and_then(|handle| normal_bindings.and_then(|bindings| bindings.get(handle.id())));
    }
}

/// Helper to register the prepare system.
pub(crate) fn register_frame_prep_system(app: &mut acacia_app::App) {
    app.add_exclusive_system(acacia_ecs::Phase::PreRender, prepare_sprite_frame_system);
}

/// Test-facing thin wrapper around the private `build_prepared_atlases`.
/// Exposed so integration tests can exercise the resolver in isolation
/// from the full frame-prep flow (which needs a real `GpuDevice`).
///
/// Not part of the public render API — callers in production code use
/// `prepare_sprite_frame_system` instead.
pub fn build_prepared_atlases_for_test(
    sprites: &[CollectedSprite],
    atlas_list: &[AssetId],
    normal_bindings: Option<&SpriteNormalMapBindings>,
) -> Vec<PreparedAtlas> {
    build_prepared_atlases(sprites, atlas_list, normal_bindings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::world::World;

    #[test]
    fn frame_prep_no_op_without_gpu() {
        let mut world = World::new();
        prepare_sprite_frame_system(&mut world);
        assert!(world.get_resource::<SpriteInstanceBuffer>().is_none());
        assert!(world.get_resource::<SpritePreparedFrame>().is_none());
    }

    #[test]
    fn next_capacity_starts_at_64() {
        assert_eq!(SpriteInstanceBuffer::next_capacity(0, 1), 64);
        assert_eq!(SpriteInstanceBuffer::next_capacity(0, 64), 64);
    }

    #[test]
    fn next_capacity_doubles_on_demand() {
        assert_eq!(SpriteInstanceBuffer::next_capacity(0, 65), 128);
        assert_eq!(SpriteInstanceBuffer::next_capacity(128, 129), 256);
        assert_eq!(SpriteInstanceBuffer::next_capacity(256, 1000), 1024);
    }

    #[test]
    fn next_capacity_no_op_when_already_sufficient() {
        assert_eq!(SpriteInstanceBuffer::next_capacity(256, 100), 256);
    }

    #[test]
    fn upload_payload_changed_skips_identical_bytes() {
        let mut buffer = SpriteInstanceBuffer::new();
        assert!(buffer.upload_payload_changed(&[1, 2, 3]));
        assert!(!buffer.upload_payload_changed(&[1, 2, 3]));
        assert!(buffer.upload_payload_changed(&[1, 2, 4]));
    }

    #[test]
    fn build_prepared_atlases_dedups_and_preserves_order() {
        use crate::instance::SpriteInstance;
        let atlas_a = AssetId::new();
        let atlas_b = AssetId::new();
        let mk = |asset_id, texture| CollectedSprite {
            sort_key: 0,
            instance: SpriteInstance {
                affine2_row0: [0.0; 3],
                affine2_row1: [0.0; 3],
                region_uv: [0; 4],
                pivot: [0; 2],
                color: [0; 4],
                flags_atlas: 0,
            },
            atlas_asset: asset_id,
            atlas_texture: texture,
            atlas_alpha_mode: AlphaMode::Premultiplied,
            normal_map: None,
            normal_texture: None,
        };

        // Sprites: A, B, A, B, A — multiple references to each atlas.
        let sprites = vec![
            mk(atlas_a, Some(TextureHandle::PLACEHOLDER)),
            mk(atlas_b, Some(TextureHandle::PLACEHOLDER)),
            mk(atlas_a, Some(TextureHandle::PLACEHOLDER)),
            mk(atlas_b, Some(TextureHandle::PLACEHOLDER)),
            mk(atlas_a, Some(TextureHandle::PLACEHOLDER)),
        ];
        // atlas_list order: A first, then B (matches first-encounter order).
        let atlas_list = vec![atlas_a, atlas_b];

        let prepared = build_prepared_atlases(&sprites, &atlas_list, None);
        assert_eq!(prepared.len(), 2);
        assert_eq!(prepared[0].asset_id, atlas_a);
        assert_eq!(prepared[1].asset_id, atlas_b);
        assert!(prepared[0].normal_texture.is_none());
        assert!(prepared[1].normal_texture.is_none());
    }

    #[test]
    fn build_prepared_atlases_reuses_metadata_scratch() {
        use crate::instance::SpriteInstance;
        let atlas_a = AssetId::new();
        let atlas_b = AssetId::new();
        let atlas_c = AssetId::new();
        let mk = |asset_id| CollectedSprite {
            sort_key: 0,
            instance: SpriteInstance {
                affine2_row0: [0.0; 3],
                affine2_row1: [0.0; 3],
                region_uv: [0; 4],
                pivot: [0; 2],
                color: [0; 4],
                flags_atlas: 0,
            },
            atlas_asset: asset_id,
            atlas_texture: Some(TextureHandle::PLACEHOLDER),
            atlas_alpha_mode: AlphaMode::Premultiplied,
            normal_map: None,
            normal_texture: None,
        };
        let sprites = vec![mk(atlas_a), mk(atlas_b), mk(atlas_a), mk(atlas_c)];
        let atlas_list = vec![atlas_a, atlas_b, atlas_c];
        let mut output = Vec::new();
        let mut metadata = HashMap::new();

        build_prepared_atlases_into(&sprites, &atlas_list, None, &mut output, &mut metadata);
        let output_capacity = output.capacity();
        let metadata_capacity = metadata.capacity();
        assert_eq!(output.len(), 3);
        assert!(output_capacity >= 3);
        assert!(metadata_capacity >= 3);
        assert!(metadata.is_empty());

        build_prepared_atlases_into(&sprites, &atlas_list, None, &mut output, &mut metadata);
        assert_eq!(output.len(), 3);
        assert_eq!(output.capacity(), output_capacity);
        assert_eq!(metadata.capacity(), metadata_capacity);
        assert!(metadata.is_empty());
    }

    #[test]
    fn build_prepared_atlases_emits_placeholder_for_unresolved_texture() {
        use crate::instance::SpriteInstance;
        let atlas = AssetId::new();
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
            atlas_texture: None, // GPU upload hasn't completed
            atlas_alpha_mode: AlphaMode::Straight,
            normal_map: None,
            normal_texture: None,
        };
        let prepared = build_prepared_atlases(&[sprite], &[atlas], None);
        assert_eq!(prepared.len(), 1);
        assert_eq!(prepared[0].texture, TextureHandle::PLACEHOLDER);
        assert!(prepared[0].normal_texture.is_none());
        // Alpha mode is preserved even when texture is missing — the
        // render feature uses it to pick the pipeline once the texture
        // eventually loads.
        assert!(matches!(prepared[0].alpha_mode, AlphaMode::Straight));
    }

    #[test]
    fn build_prepared_atlases_resolves_normal_map_via_bindings() {
        use crate::instance::SpriteInstance;
        use acacia_image::Image;
        use acacia_loader::Handle;

        let atlas = AssetId::new();
        let normal_image_id = AssetId::new();
        let normal_handle = Handle::<Image>::new(normal_image_id);
        let sprite_with_normal = CollectedSprite {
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
            atlas_texture: Some(TextureHandle::PLACEHOLDER),
            atlas_alpha_mode: AlphaMode::Premultiplied,
            normal_map: Some(normal_handle),
            normal_texture: None,
        };

        let mut bindings = SpriteNormalMapBindings::new();
        let normal_texture = TextureHandle::PLACEHOLDER;
        bindings.insert(normal_image_id, normal_texture);

        let prepared = build_prepared_atlases(&[sprite_with_normal], &[atlas], Some(&bindings));
        assert_eq!(prepared.len(), 1);
        assert_eq!(
            prepared[0].normal_texture,
            Some(normal_texture),
            "normal_texture should be resolved from SpriteNormalMapBindings"
        );
    }

    #[test]
    fn build_prepared_atlases_normal_none_when_sprite_has_no_normal_map() {
        use crate::instance::SpriteInstance;

        let atlas = AssetId::new();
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
            atlas_texture: Some(TextureHandle::PLACEHOLDER),
            atlas_alpha_mode: AlphaMode::Premultiplied,
            normal_map: None,
            normal_texture: None,
        };

        let bindings = SpriteNormalMapBindings::new();
        let prepared = build_prepared_atlases(&[sprite], &[atlas], Some(&bindings));
        assert_eq!(prepared.len(), 1);
        assert!(
            prepared[0].normal_texture.is_none(),
            "sprite without normal_map should yield normal_texture = None"
        );
    }
}
