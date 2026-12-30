//! Shared 2D shelf-packed `Rgba16Float` light cookie and IES lookup atlas.
//!
//! Used by 3D lighting (`acacia-material`) and reusable by 2D lighting
//! (`acacia-light2d`) so there is one atlas implementation across dimensions:
//!
//! - Atlas dimensions are controlled by [`LIGHT_COOKIE_ATLAS_SIZE`]; any cookie
//!   exceeding [`LIGHT_COOKIE_MAX_SLOT_SIZE`] is scaled down aspect-preservingly.
//! - A full atlas evicts entries unused in the current frame; if still full,
//!   [`CookieAtlasError::AtlasFull`] is returned so the caller draws the light
//!   without its cookie rather than failing the frame.
//! - Change stamps track asset reloads (`Arc::ptr_eq`), runtime texture pixel
//!   revisions, and render texture write revisions so changing cookies re-copy
//!   on the frame they changed and perform zero copies on idle frames.
//! - Loading assets return [`CookieAtlasError::NotReady`] without blocking or
//!   flashing white.

use std::collections::HashMap;
use std::sync::Arc;

use acacia_core::engine::{TextureRefParts, texture_ref_parts};
use acacia_core::{AssetId, TextureColorSpace, TextureRef};
use acacia_ecs::World;
use acacia_gpu::api::{
    CommandEncoderDescriptor, RenderPassColorAttachment, RenderPassDescriptor, TexelCopyTextureInfo,
    Texture as ApiTexture, TextureView as ApiTextureView,
};
use acacia_gpu::{
    GpuDevice, GpuTextureId, RenderTextureEntry, RenderTextureRegistry, RuntimeTextureEntry, RuntimeTextureRegistry,
    TextureStore,
};
use acacia_image::Texture;
use acacia_loader::{AssetServer, Handle as AssetHandle};
use acacia_rhi::{
    AttachmentOps, BufferDataLayout, Extent3d, Handle, LoadOp, Origin3d, StoreOp, TextureAspect, TextureDescriptor,
    TextureDimension, TextureFormat as RhiTextureFormat, TextureFormatFeatures, TextureUsages, TextureViewDescriptor,
};
use acacia_shader::ShaderVariantCache;
use half::f16;

use crate::context::RenderPassContext;
use crate::filters::{ColorMatrixAlphaMode, ColorMatrixSpec, FilterGpu, FilterRegion, FilterUniformSlot};
use crate::render_texture_asset::{AssetTargets, resolve_camera_target};
use crate::texture_resolve::{TextureResolveError, resolve_rgba8_pixels, resolve_sampled, texture_asset_handle};

/// Width and height in texels of the shared light cookie atlas.
pub const LIGHT_COOKIE_ATLAS_SIZE: u32 = 2048;

/// Maximum texel width or height granted to a single cookie in the atlas.
/// Cookies larger than this share are scaled down aspect-preservingly.
pub const LIGHT_COOKIE_MAX_SLOT_SIZE: u32 = 512;

/// One-texel gutter separating adjacent shelf entries to avoid bleed.
pub const LIGHT_COOKIE_ATLAS_PADDING: u32 = 1;

/// Distinct entry kinds that can occupy shelves in [`CookieAtlas`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CookieKey {
    /// A 2D projection cookie sampled in linear RGB*A.
    Cookie(TextureRef),
    /// A decoded 3D IES photometric lookup table sampled in linear R.
    IesProfile(TextureRef),
}

/// Allocated texel rectangle inside the atlas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AtlasRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl AtlasRect {
    /// Normalized `[u_min, v_min, u_size, v_size]` inset by half a texel on
    /// every side so bilinear sampling stays inside this entry.
    pub fn uv_rect(self, atlas_size: u32) -> [f32; 4] {
        let inv = 1.0 / (atlas_size.max(1) as f32);
        let u_min = (self.x as f32 + 0.5) * inv;
        let v_min = (self.y as f32 + 0.5) * inv;
        let u_size = (self.width.saturating_sub(1) as f32) * inv;
        let v_size = (self.height.saturating_sub(1) as f32) * inv;
        [u_min, v_min, u_size, v_size]
    }
}

/// Scale `(width, height)` down aspect-preservingly so neither side exceeds
/// `max_side`, clamping both sides to `1..=max_side`.
pub fn clamped_cookie_extent(width: u32, height: u32, max_side: u32) -> (u32, u32) {
    let max_side = max_side.max(1);
    let w = width.max(1);
    let h = height.max(1);
    if w <= max_side && h <= max_side {
        return (w, h);
    }
    let scale = (max_side as f64) / (w.max(h) as f64);
    (
        ((w as f64 * scale).round() as u32).clamp(1, max_side),
        ((h as f64 * scale).round() as u32).clamp(1, max_side),
    )
}

/// Why a cookie or IES profile could not be placed in [`CookieAtlas`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CookieAtlasError {
    #[error("cookie texture asset is not loaded yet")]
    NotReady,
    #[error("cookie atlas is full for this frame")]
    AtlasFull,
    #[error("cookie texture format or contents are not supported")]
    Unsupported,
    #[error("GPU resources are unavailable for cookie atlas upload")]
    GpuUnavailable,
}

/// Diagnostic counters for tests and profiling.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CookieAtlasStats {
    /// Total GPU copies/uploads performed across all frames.
    pub copy_count: u64,
    /// Number of shelf repacks triggered to reclaim stale entries.
    pub repack_count: u64,
    /// Number of entries currently resident in the atlas.
    pub resident_count: usize,
}

/// Change stamp identifying one concrete revision of a cookie source.
#[derive(Clone, Debug)]
pub enum CookieStamp {
    /// Imported texture asset: keeps the asset handle resident and compares
    /// loaded `Arc<Texture>` identity with `Arc::ptr_eq`.
    Asset {
        _handle: AssetHandle<Texture>,
        image: Arc<Texture>,
    },
    /// Runtime texture revision bumped on `set_pixel` / `set_pixels`.
    Runtime { handle_bits: u64, revision: u64 },
    /// Render texture (or resolved render texture asset) revision bumped on
    /// render-pass or blit writes.
    Render { handle_bits: u64, revision: u64 },
    /// Synthetic revision for pure-CPU packer tests.
    Manual(u64),
}

impl PartialEq for CookieStamp {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Asset { image: a, .. }, Self::Asset { image: b, .. }) => Arc::ptr_eq(a, b),
            (
                Self::Runtime {
                    handle_bits: ha,
                    revision: ra,
                },
                Self::Runtime {
                    handle_bits: hb,
                    revision: rb,
                },
            ) => ha == hb && ra == rb,
            (
                Self::Render {
                    handle_bits: ha,
                    revision: ra,
                },
                Self::Render {
                    handle_bits: hb,
                    revision: rb,
                },
            ) => ha == hb && ra == rb,
            (Self::Manual(a), Self::Manual(b)) => a == b,
            _ => false,
        }
    }
}

impl Eq for CookieStamp {}

#[derive(Clone, Copy, Debug)]
struct Shelf {
    y: u32,
    height: u32,
    cursor_x: u32,
}

#[derive(Clone, Debug)]
struct EntryRecord {
    rect: AtlasRect,
    stamp: CookieStamp,
    last_used_frame: u64,
}

/// Result of querying or placing an entry in [`CookieAtlasPacker`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub rect: AtlasRect,
    pub uv_rect: [f32; 4],
    /// `true` when the caller must copy pixels into `rect` this frame.
    pub needs_copy: bool,
    /// `true` when stale entries were evicted and the shelves repacked,
    /// invalidating any earlier placements from previous frames.
    pub repacked: bool,
}

/// Pure-CPU shelf packer and change-stamp cache backing [`CookieAtlas`].
pub struct CookieAtlasPacker {
    atlas_size: u32,
    max_slot_size: u32,
    frame_index: u64,
    next_y: u32,
    shelves: Vec<Shelf>,
    entries: HashMap<CookieKey, EntryRecord>,
    stats: CookieAtlasStats,
}

impl CookieAtlasPacker {
    pub fn new(atlas_size: u32, max_slot_size: u32) -> Self {
        let atlas_size = atlas_size.max(1);
        let max_slot_size = max_slot_size.clamp(1, atlas_size);
        Self {
            atlas_size,
            max_slot_size,
            frame_index: 0,
            next_y: 0,
            shelves: Vec::new(),
            entries: HashMap::new(),
            stats: CookieAtlasStats::default(),
        }
    }

    pub fn atlas_size(&self) -> u32 {
        self.atlas_size
    }

    pub fn max_slot_size(&self) -> u32 {
        self.max_slot_size
    }

    pub fn begin_frame(&mut self) {
        self.frame_index = self.frame_index.wrapping_add(1);
    }

    pub fn stats(&self) -> CookieAtlasStats {
        CookieAtlasStats {
            resident_count: self.entries.len(),
            ..self.stats
        }
    }

    /// Check whether `key` is already resident with an unchanged `stamp` and
    /// touch its frame timestamp. Returns its UV rect when no upload is needed.
    pub fn touch_if_unchanged(&mut self, key: CookieKey, stamp: &CookieStamp) -> Option<[f32; 4]> {
        let entry = self.entries.get_mut(&key)?;
        if &entry.stamp != stamp {
            return None;
        }
        entry.last_used_frame = self.frame_index;
        Some(entry.rect.uv_rect(self.atlas_size))
    }

    /// Record that a GPU copy occurred for an entry.
    pub fn record_copy(&mut self) {
        self.stats.copy_count += 1;
    }

    /// Ensure `key` has a slot for `(raw_width, raw_height)` (clamped to
    /// `max_slot_size`) and `stamp`.
    ///
    /// If the atlas has no room for a new entry, entries unused in the current
    /// frame are evicted and shelves are repacked once. If still full, returns
    /// [`CookieAtlasError::AtlasFull`].
    pub fn place(
        &mut self,
        key: CookieKey,
        raw_width: u32,
        raw_height: u32,
        stamp: CookieStamp,
    ) -> Result<Placement, CookieAtlasError> {
        let (width, height) = clamped_cookie_extent(raw_width, raw_height, self.max_slot_size);
        if let Some(entry) = self.entries.get_mut(&key)
            && entry.rect.width == width
            && entry.rect.height == height
        {
            entry.last_used_frame = self.frame_index;
            let needs_copy = entry.stamp != stamp;
            if needs_copy {
                entry.stamp = stamp;
            }
            return Ok(Placement {
                rect: entry.rect,
                uv_rect: entry.rect.uv_rect(self.atlas_size),
                needs_copy,
                repacked: false,
            });
        }

        // Remove stale sizing for this key if its dimensions changed.
        let existed = self.entries.remove(&key).is_some();
        if let Some(rect) = self.allocate_rect(width, height) {
            self.entries.insert(
                key,
                EntryRecord {
                    rect,
                    stamp,
                    last_used_frame: self.frame_index,
                },
            );
            return Ok(Placement {
                rect,
                uv_rect: rect.uv_rect(self.atlas_size),
                needs_copy: true,
                repacked: false,
            });
        }

        // Try reclaiming entries unused in this frame (or old space from resize).
        let has_reclaimable = existed
            || self
                .entries
                .values()
                .any(|entry| entry.last_used_frame != self.frame_index);
        if !has_reclaimable {
            return Err(CookieAtlasError::AtlasFull);
        }

        let current_frame = self.frame_index;
        let active: Vec<(CookieKey, AtlasRect, CookieStamp)> = self
            .entries
            .drain()
            .filter(|(_, entry)| entry.last_used_frame == current_frame)
            .map(|(k, entry)| (k, entry.rect, entry.stamp))
            .collect();

        self.shelves.clear();
        self.next_y = 0;
        self.stats.repack_count += 1;

        for (active_key, old_rect, active_stamp) in active {
            if let Some(new_rect) = self.allocate_rect(old_rect.width, old_rect.height) {
                self.entries.insert(
                    active_key,
                    EntryRecord {
                        rect: new_rect,
                        stamp: active_stamp,
                        last_used_frame: current_frame,
                    },
                );
            }
        }

        let Some(rect) = self.allocate_rect(width, height) else {
            return Err(CookieAtlasError::AtlasFull);
        };
        self.entries.insert(
            key,
            EntryRecord {
                rect,
                stamp,
                last_used_frame: current_frame,
            },
        );
        Ok(Placement {
            rect,
            uv_rect: rect.uv_rect(self.atlas_size),
            needs_copy: true,
            repacked: true,
        })
    }

    /// Force every entry currently resident to be re-copied on its next
    /// placement (used after a shelf repack).
    pub fn invalidate_stamps_for_repack(&mut self) {
        for entry in self.entries.values_mut() {
            entry.stamp = CookieStamp::Manual(u64::MAX);
        }
    }

    fn allocate_rect(&mut self, width: u32, height: u32) -> Option<AtlasRect> {
        let padded_w = width.checked_add(LIGHT_COOKIE_ATLAS_PADDING)?;
        let padded_h = height.checked_add(LIGHT_COOKIE_ATLAS_PADDING)?;
        if width > self.atlas_size || height > self.atlas_size {
            return None;
        }

        // First-fit shelf whose height accommodates `height` (within 2x to keep
        // packing tight).
        for shelf in &mut self.shelves {
            if shelf.height >= height
                && shelf.height <= height.saturating_mul(2).max(height)
                && shelf.cursor_x.saturating_add(width) <= self.atlas_size
            {
                let rect = AtlasRect {
                    x: shelf.cursor_x,
                    y: shelf.y,
                    width,
                    height,
                };
                shelf.cursor_x = shelf.cursor_x.saturating_add(padded_w);
                return Some(rect);
            }
        }

        if self.next_y.saturating_add(height) > self.atlas_size {
            return None;
        }
        let y = self.next_y;
        self.next_y = self.next_y.saturating_add(padded_h);
        self.shelves.push(Shelf {
            y,
            height,
            cursor_x: padded_w,
        });
        Some(AtlasRect { x: 0, y, width, height })
    }
}

/// GPU-backed shared 2D cookie & IES atlas.
///
/// The `Rgba16Float` atlas texture is allocated lazily on the first upload so
/// scenes without cookies or IES profiles allocate zero atlas memory.
pub struct CookieAtlas {
    packer: CookieAtlasPacker,
    texture: Option<ApiTexture>,
    view: Option<ApiTextureView>,
    blit_uniform: FilterUniformSlot,
}

impl Default for CookieAtlas {
    fn default() -> Self {
        Self::new()
    }
}

impl CookieAtlas {
    pub fn new() -> Self {
        Self::with_limits(LIGHT_COOKIE_ATLAS_SIZE, LIGHT_COOKIE_MAX_SLOT_SIZE)
    }

    pub fn with_limits(atlas_size: u32, max_slot_size: u32) -> Self {
        Self {
            packer: CookieAtlasPacker::new(atlas_size, max_slot_size),
            texture: None,
            view: None,
            blit_uniform: FilterUniformSlot::new("acacia_light_cookie_blit"),
        }
    }

    pub fn begin_frame(&mut self) {
        self.packer.begin_frame();
    }

    pub fn atlas_size(&self) -> u32 {
        self.packer.atlas_size()
    }

    pub fn stats(&self) -> CookieAtlasStats {
        self.packer.stats()
    }

    /// The GPU view of the atlas if at least one entry has been uploaded.
    pub fn view(&self) -> Option<&ApiTextureView> {
        self.view.as_ref()
    }

    /// Ensure the `Rgba16Float` atlas texture exists on `gpu`.
    fn ensure_gpu_texture(&mut self, gpu: &GpuDevice) -> Result<(), CookieAtlasError> {
        if self.texture.is_some() {
            return Ok(());
        }
        let size = self.packer.atlas_size().min(gpu.limits().max_texture_dimension_2d);
        if size != self.packer.atlas_size() {
            self.packer = CookieAtlasPacker::new(size, self.packer.max_slot_size().min(size));
        }
        let desc = TextureDescriptor::new(
            Extent3d {
                width: size,
                height: size,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            RhiTextureFormat::Rgba16Float,
            TextureUsages::TEXTURE_BINDING | TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_DST,
        )
        .with_label("acacia_light_cookie_atlas");
        let texture = gpu
            .create_texture(&desc)
            .map_err(|_| CookieAtlasError::GpuUnavailable)?;
        let view = texture.create_view(&TextureViewDescriptor {
            label: Some("acacia_light_cookie_atlas_view".into()),
            ..Default::default()
        });
        self.texture = Some(texture);
        self.view = Some(view);
        Ok(())
    }

    /// Resolve a 2D cookie [`TextureRef`] into the atlas, copying only when
    /// newly inserted or when its change stamp advanced.
    pub fn resolve_cookie(&mut self, world: &mut World, texture: TextureRef) -> Result<[f32; 4], CookieAtlasError> {
        let key = CookieKey::Cookie(texture);
        let (stamp, raw_w, raw_h) = inspect_cookie_source(world, texture)?;
        if let Some(uv) = self.packer.touch_if_unchanged(key, &stamp) {
            return Ok(uv);
        }

        let gpu = world
            .get_resource::<GpuDevice>()
            .ok_or(CookieAtlasError::GpuUnavailable)?
            .clone();
        self.ensure_gpu_texture(&gpu)?;

        let placement = self.packer.place(key, raw_w, raw_h, stamp)?;
        if placement.repacked {
            // Re-uploaded entries on later calls in this or the next frame will
            // refresh into their new rects; this key is copied right now.
            self.packer.invalidate_stamps_for_repack();
            // Restore current key's stamp so it does not re-copy next frame.
            let (fresh_stamp, _, _) = inspect_cookie_source(world, texture)?;
            let _ = self.packer.place(key, raw_w, raw_h, fresh_stamp);
        }

        if placement.needs_copy {
            self.copy_cookie_to_rect(world, &gpu, texture, placement.rect)?;
            self.packer.record_copy();
        }
        Ok(placement.uv_rect)
    }

    /// Resolve a linear CPU-decoded RGBA8 data texture (such as an IES profile)
    /// into the atlas as linear `Rgba16Float` data (`[v, v, v, 1.0]`).
    ///
    /// `decode` is called only when the entry is missing or its change stamp
    /// advanced; idle frames return the cached UV rect without decoding or
    /// uploading.
    pub fn resolve_linear_data<M>(
        &mut self,
        world: &World,
        key: CookieKey,
        texture: TextureRef,
        max_source_side: u32,
        decode: impl FnOnce(u32, u32, &[u8]) -> Result<(u32, u32, Vec<f32>, M), CookieAtlasError>,
    ) -> Result<([f32; 4], Option<M>), CookieAtlasError> {
        let (stamp, _, _) = inspect_cookie_source(world, texture)?;
        if let Some(uv) = self.packer.touch_if_unchanged(key, &stamp) {
            return Ok((uv, None));
        }

        let pixels = resolve_rgba8_pixels(world, texture, max_source_side).map_err(map_resolve_err)?;
        let (lut_w, lut_h, values, meta) = decode(pixels.width, pixels.height, &pixels.rgba)?;
        if lut_w == 0 || lut_h == 0 || values.len() != (lut_w as usize) * (lut_h as usize) {
            return Err(CookieAtlasError::Unsupported);
        }

        let gpu = world
            .get_resource::<GpuDevice>()
            .ok_or(CookieAtlasError::GpuUnavailable)?
            .clone();
        self.ensure_gpu_texture(&gpu)?;

        let placement = self.packer.place(key, lut_w, lut_h, stamp)?;
        if placement.repacked {
            self.packer.invalidate_stamps_for_repack();
            let (fresh_stamp, _, _) = inspect_cookie_source(world, texture)?;
            let _ = self.packer.place(key, lut_w, lut_h, fresh_stamp);
        }

        if placement.needs_copy {
            let sampled = if placement.rect.width == lut_w && placement.rect.height == lut_h {
                values
            } else {
                resample_scalar_grid(&values, lut_w, lut_h, placement.rect.width, placement.rect.height)
            };
            self.write_scalar_f16_to_rect(&gpu, placement.rect, &sampled)?;
            self.packer.record_copy();
        }
        Ok((placement.uv_rect, Some(meta)))
    }

    fn write_scalar_f16_to_rect(
        &self,
        gpu: &GpuDevice,
        rect: AtlasRect,
        values: &[f32],
    ) -> Result<(), CookieAtlasError> {
        let atlas = self.texture.as_ref().ok_or(CookieAtlasError::GpuUnavailable)?;
        let one = f16::from_f32(1.0).to_bits();
        let mut words = Vec::with_capacity(values.len() * 4);
        for &v in values {
            let h = f16::from_f32(v).to_bits();
            words.extend_from_slice(&[h, h, h, one]);
        }
        gpu.write_texture(
            TexelCopyTextureInfo {
                texture: atlas,
                mip_level: 0,
                origin: Origin3d {
                    x: rect.x,
                    y: rect.y,
                    z: 0,
                },
                aspect: TextureAspect::All,
            },
            bytemuck::cast_slice(&words),
            BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(rect.width * 8),
                rows_per_image: Some(rect.height),
            },
            Extent3d {
                width: rect.width,
                height: rect.height,
                depth_or_array_layers: 1,
            },
        )
        .map(|_| ())
        .map_err(|_| CookieAtlasError::GpuUnavailable)
    }

    fn copy_cookie_to_rect(
        &self,
        world: &mut World,
        gpu: &GpuDevice,
        texture: TextureRef,
        rect: AtlasRect,
    ) -> Result<(), CookieAtlasError> {
        if let Some(filters) = try_resolve_filter_gpu(world, gpu) {
            let src_gpu = resolve_sampled(world, texture, TextureColorSpace::Srgb).map_err(map_resolve_err)?;
            let destroy_temp = matches!(texture_ref_parts(texture), TextureRefParts::Asset(_));
            let result = self.blit_gpu_texture_to_rect(world, gpu, &filters, src_gpu, rect);
            if destroy_temp && let Some(mut textures) = world.get_resource_mut::<TextureStore>() {
                let _ = textures.destroy(src_gpu);
            }
            return result;
        }

        // Minimal headless/test fallback without FilterGpu: upload RGBA8 pixels directly.
        let pixels = resolve_rgba8_pixels(world, texture, 16_384).map_err(map_resolve_err)?;
        self.write_rgba8_srgb_to_rect(gpu, rect, pixels.width, pixels.height, &pixels.rgba)
    }

    fn blit_gpu_texture_to_rect(
        &self,
        world: &mut World,
        gpu: &GpuDevice,
        filters: &FilterGpu,
        src_gpu: GpuTextureId,
        rect: AtlasRect,
    ) -> Result<(), CookieAtlasError> {
        let atlas_view = self.view.as_ref().ok_or(CookieAtlasError::GpuUnavailable)?;
        let textures = world
            .get_resource::<TextureStore>()
            .ok_or(CookieAtlasError::GpuUnavailable)?;
        if textures
            .sample_count(src_gpu)
            .map_err(|_| CookieAtlasError::GpuUnavailable)?
            != 1
        {
            return Err(CookieAtlasError::Unsupported);
        }
        let src_format = textures.format(src_gpu).map_err(|_| CookieAtlasError::GpuUnavailable)?;
        let filterable = gpu.texture_format_capabilities(src_format).is_some_and(|caps| {
            caps.allowed_usages.contains(TextureUsages::TEXTURE_BINDING)
                && caps.features.contains(TextureFormatFeatures::FILTERABLE)
        });
        if !filterable {
            return Err(CookieAtlasError::Unsupported);
        }
        let source_view = textures.view(src_gpu).map_err(|_| CookieAtlasError::GpuUnavailable)?;

        let region = FilterRegion::full()
            .with_viewport([rect.x as f32, rect.y as f32, rect.width as f32, rect.height as f32])
            .with_scissor([rect.x, rect.y, rect.width, rect.height]);
        let spec = ColorMatrixSpec {
            rows: [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]],
            alpha_scale: 1.0,
            saturation: 1.0,
            alpha_mode: ColorMatrixAlphaMode::HdrStraight,
            region,
        };

        let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
            label: Some("acacia_light_cookie_copy"),
        });
        {
            let pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("acacia_light_cookie_copy"),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: atlas_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: AttachmentOps {
                        load: LoadOp::Load,
                        store: StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            let mut ctx = RenderPassContext::new(pass);
            crate::filters::record_color_matrix(
                &mut ctx,
                gpu,
                filters,
                &self.blit_uniform,
                RhiTextureFormat::Rgba16Float,
                1,
                source_view,
                None,
                &spec,
            )
            .map_err(|_| CookieAtlasError::GpuUnavailable)?;
        }
        gpu.submit(encoder.finish())
            .map_err(|_| CookieAtlasError::GpuUnavailable)?;
        Ok(())
    }

    fn write_rgba8_srgb_to_rect(
        &self,
        gpu: &GpuDevice,
        rect: AtlasRect,
        src_w: u32,
        src_h: u32,
        rgba: &[u8],
    ) -> Result<(), CookieAtlasError> {
        let atlas = self.texture.as_ref().ok_or(CookieAtlasError::GpuUnavailable)?;
        let mut words = Vec::with_capacity((rect.width as usize) * (rect.height as usize) * 4);
        for dy in 0..rect.height {
            let sy = ((dy as u64 * src_h as u64) / rect.height as u64).min(src_h as u64 - 1) as usize;
            for dx in 0..rect.width {
                let sx = ((dx as u64 * src_w as u64) / rect.width as u64).min(src_w as u64 - 1) as usize;
                let idx = (sy * src_w as usize + sx) * 4;
                let linear = acacia_core::Color::new(
                    rgba[idx] as f32 / 255.0,
                    rgba[idx + 1] as f32 / 255.0,
                    rgba[idx + 2] as f32 / 255.0,
                    rgba[idx + 3] as f32 / 255.0,
                )
                .to_linear();
                words.extend_from_slice(&[
                    f16::from_f32(linear.x).to_bits(),
                    f16::from_f32(linear.y).to_bits(),
                    f16::from_f32(linear.z).to_bits(),
                    f16::from_f32(linear.w).to_bits(),
                ]);
            }
        }
        gpu.write_texture(
            TexelCopyTextureInfo {
                texture: atlas,
                mip_level: 0,
                origin: Origin3d {
                    x: rect.x,
                    y: rect.y,
                    z: 0,
                },
                aspect: TextureAspect::All,
            },
            bytemuck::cast_slice(&words),
            BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(rect.width * 8),
                rows_per_image: Some(rect.height),
            },
            Extent3d {
                width: rect.width,
                height: rect.height,
                depth_or_array_layers: 1,
            },
        )
        .map(|_| ())
        .map_err(|_| CookieAtlasError::GpuUnavailable)
    }
}

fn try_resolve_filter_gpu(world: &mut World, gpu: &GpuDevice) -> Option<FilterGpu> {
    if let Some(filters) = world.get_resource::<FilterGpu>()
        && filters.device_id() == gpu.id()
    {
        return Some(filters.clone());
    }
    let built = {
        let shaders = world.get_resource::<ShaderVariantCache>()?;
        FilterGpu::new(gpu, &shaders).ok()?
    };
    world.insert_resource(built.clone());
    Some(built)
}

fn inspect_cookie_source(world: &World, texture: TextureRef) -> Result<(CookieStamp, u32, u32), CookieAtlasError> {
    match texture_ref_parts(texture) {
        TextureRefParts::Nil => Err(CookieAtlasError::NotReady),
        TextureRefParts::Asset(id) => inspect_asset(world, id),
        TextureRefParts::RenderAsset(id) => inspect_render_asset(world, texture, id),
        TextureRefParts::Runtime(bits) => inspect_runtime(world, bits),
        TextureRefParts::Render(bits) => inspect_render(world, bits),
    }
}

fn inspect_asset(world: &World, id: AssetId) -> Result<(CookieStamp, u32, u32), CookieAtlasError> {
    let server = world.get_resource::<AssetServer>().ok_or(CookieAtlasError::NotReady)?;
    let handle = texture_asset_handle(&server, id).map_err(map_resolve_err)?;
    let image = handle.get().ok_or(CookieAtlasError::NotReady)?;
    if !acacia_image::engine::texture_is_data_complete(&image) {
        return Err(CookieAtlasError::Unsupported);
    }
    let (w, h) = (image.width(), image.height());
    Ok((CookieStamp::Asset { _handle: handle, image }, w, h))
}

fn inspect_render_asset(
    world: &World,
    texture: TextureRef,
    _id: AssetId,
) -> Result<(CookieStamp, u32, u32), CookieAtlasError> {
    let handle_bits = resolve_camera_target(world, texture)
        .handle_bits()
        .ok_or(CookieAtlasError::NotReady)?;
    // Ensure AssetTargets is still valid before querying registry.
    if world.get_resource::<AssetTargets>().is_none() {
        return Err(CookieAtlasError::NotReady);
    }
    inspect_render(world, handle_bits)
}

fn inspect_runtime(world: &World, bits: u64) -> Result<(CookieStamp, u32, u32), CookieAtlasError> {
    let handle = Handle::<RuntimeTextureEntry>::from_bits(bits).ok_or(CookieAtlasError::Unsupported)?;
    let registry = world
        .get_resource::<RuntimeTextureRegistry>()
        .ok_or(CookieAtlasError::NotReady)?;
    let entry = registry.get(handle).ok_or(CookieAtlasError::NotReady)?;
    let revision = registry.revision(handle).ok_or(CookieAtlasError::NotReady)?;
    Ok((
        CookieStamp::Runtime {
            handle_bits: bits,
            revision,
        },
        entry.width,
        entry.height,
    ))
}

fn inspect_render(world: &World, bits: u64) -> Result<(CookieStamp, u32, u32), CookieAtlasError> {
    let handle = Handle::<RenderTextureEntry>::from_bits(bits).ok_or(CookieAtlasError::Unsupported)?;
    let registry = world
        .get_resource::<RenderTextureRegistry>()
        .ok_or(CookieAtlasError::NotReady)?;
    let entry = registry.get(handle).ok_or(CookieAtlasError::NotReady)?;
    let revision = registry.revision(handle).ok_or(CookieAtlasError::NotReady)?;
    Ok((
        CookieStamp::Render {
            handle_bits: bits,
            revision,
        },
        entry.width,
        entry.height,
    ))
}

fn map_resolve_err(error: TextureResolveError) -> CookieAtlasError {
    match error {
        TextureResolveError::Nil
        | TextureResolveError::MissingResource(_)
        | TextureResolveError::UnknownAsset(_)
        | TextureResolveError::AssetNotLoaded { .. }
        | TextureResolveError::InvalidRenderTextureAsset(_)
        | TextureResolveError::StaleHandle(_) => CookieAtlasError::NotReady,
        TextureResolveError::WrongAssetType { .. }
        | TextureResolveError::UnsampleableImage(_)
        | TextureResolveError::NoCpuPixels(_)
        | TextureResolveError::UnsupportedPixelFormat(_)
        | TextureResolveError::DimensionsOutOfRange { .. }
        | TextureResolveError::IncompletePixelData(_) => CookieAtlasError::Unsupported,
        TextureResolveError::GpuTextureCreation(_) => CookieAtlasError::GpuUnavailable,
    }
}

fn resample_scalar_grid(values: &[f32], src_w: u32, src_h: u32, dst_w: u32, dst_h: u32) -> Vec<f32> {
    let mut out = Vec::with_capacity((dst_w as usize) * (dst_h as usize));
    for dy in 0..dst_h {
        let v = if dst_h > 1 { dy as f32 / (dst_h - 1) as f32 } else { 0.0 };
        let fy = v * (src_h.saturating_sub(1) as f32);
        let y0 = (fy.floor() as u32).min(src_h - 1);
        let y1 = (y0 + 1).min(src_h - 1);
        let ty = fy - y0 as f32;
        for dx in 0..dst_w {
            let u = if dst_w > 1 { dx as f32 / (dst_w - 1) as f32 } else { 0.0 };
            let fx = u * (src_w.saturating_sub(1) as f32);
            let x0 = (fx.floor() as u32).min(src_w - 1);
            let x1 = (x0 + 1).min(src_w - 1);
            let tx = fx - x0 as f32;
            let c00 = values[(y0 * src_w + x0) as usize];
            let c10 = values[(y0 * src_w + x1) as usize];
            let c01 = values[(y1 * src_w + x0) as usize];
            let c11 = values[(y1 * src_w + x1) as usize];
            let a = c00 + (c10 - c00) * tx;
            let b = c01 + (c11 - c01) * tx;
            out.push(a + (b - a) * ty);
        }
    }
    out
}

#[cfg(test)]
#[path = "tests/cookie_atlas.rs"]
mod tests;
