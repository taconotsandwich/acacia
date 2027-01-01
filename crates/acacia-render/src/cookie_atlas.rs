//! Shared 2D shelf-packed `Rgba16Float` light cookie and IES lookup atlas.
//!
//! Used by 3D lighting (`acacia-material`) and reusable by 2D lighting
//! (`acacia-light2d`) so there is one atlas implementation across dimensions:
//!
//! - Atlas dimensions are controlled by [`LIGHT_COOKIE_ATLAS_SIZE`] (2048); any
//!   cookie exceeding [`LIGHT_COOKIE_MAX_SLOT_SIZE`] (512) is scaled down
//!   aspect-preservingly. With [`LIGHT_COOKIE_ATLAS_PADDING`] (1 px) between
//!   entries, three 512x512 cookies occupy `3 * 512 + 2 = 1538` texels while
//!   four need `4 * 512 + 3 = 2051 > 2048`, so the atlas holds up to 9
//!   full-size 512x512 cookies (a 3x3 grid) plus leftover strips for smaller
//!   cookies and IES lookup tables.
//! - A full atlas transactionally attempts to evict entries unused in the
//!   current frame and repack active entries in deterministic key order; if the
//!   new entry still does not fit, no existing entry is evicted or moved and
//!   [`CookieAtlasError::AtlasFull`] is returned so the caller draws the light
//!   without its cookie rather than failing the frame.
//! - Change stamps track asset reloads (`Arc::ptr_eq`), runtime texture pixel
//!   revisions, and render texture write revisions so changing cookies re-copy
//!   on the frame they changed and perform zero copies on idle frames.
//! - Loading assets return [`CookieAtlasError::NotReady`] without blocking or
//!   flashing white.

use acacia_core::engine::{TextureRefParts, texture_ref_parts};
use acacia_core::{AssetId, TextureColorSpace, TextureRef};
use acacia_ecs::World;
use acacia_gpu::api::{
    CommandEncoderDescriptor, RenderPassColorAttachment, RenderPassDescriptor, TexelCopyTextureInfo,
    Texture as ApiTexture, TextureView as ApiTextureView,
};
use acacia_gpu::{
    GpuDevice, GpuTextureId, RuntimeRenderTextureEntry, RuntimeRenderTextureRegistry, RuntimeTextureEntry,
    RuntimeTextureRegistry, TextureStore,
};
use acacia_loader::AssetServer;
use acacia_rhi::{
    AttachmentOps, BufferDataLayout, Extent3d, Handle, LoadOp, Origin3d, StoreOp, TextureAspect, TextureDescriptor,
    TextureDimension, TextureFormat as RhiTextureFormat, TextureFormatFeatures, TextureUsages, TextureViewDescriptor,
};
use acacia_shader::ShaderVariantCache;
use half::f16;

use crate::context::RenderPassContext;
use crate::filters::{ColorMatrixAlphaMode, ColorMatrixSpec, FilterGpu, FilterRegion, FilterUniformSlot};
use crate::render_texture_asset::{AssetTargets, resolve_camera_target};
use crate::texture_resolve::{
    ResolvedTexturePixels, TextureResolveError, resolve_rgba8_pixels, resolve_sampled, texture_asset_handle,
};

mod packer;

pub use packer::{
    AtlasRect, COOKIE_ATLAS_IDLE_EVICT_FRAMES, CookieAtlasError, CookieAtlasPacker, CookieAtlasStats, CookieKey,
    CookieStamp, LIGHT_COOKIE_ATLAS_PADDING, LIGHT_COOKIE_ATLAS_SIZE, LIGHT_COOKIE_MAX_SLOT_SIZE, Placement,
    clamped_cookie_extent,
};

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

    pub fn mark_active(&mut self, key: CookieKey) {
        self.packer.mark_active(key);
    }

    pub fn contains_key(&self, key: CookieKey) -> bool {
        self.packer.contains_key(key)
    }

    pub fn evict_idle(&mut self, max_idle_frames: u64) -> usize {
        let evicted = self.packer.evict_idle(max_idle_frames);
        if self.packer.is_empty() {
            self.texture = None;
            self.view = None;
        }
        evicted
    }

    pub fn clear_and_release_gpu(&mut self) {
        self.packer.clear();
        self.texture = None;
        self.view = None;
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

        // Prepare and validate the copy source before allocating or repacking
        // an atlas slot so unsupported sources never mutate packer state or
        // get registered as unchanged on a later frame.
        let copy_source = prepare_cookie_copy_source(world, &gpu, texture)?;
        let existed_before = self.packer.contains_key(key);

        let result = (|| -> Result<[f32; 4], CookieAtlasError> {
            self.ensure_gpu_texture(&gpu)?;
            let placement = self.packer.place(key, raw_w, raw_h, stamp)?;
            if placement.needs_copy {
                if let Err(err) = self.execute_cookie_copy(world, &gpu, &copy_source, placement.rect) {
                    if existed_before {
                        self.packer.mark_needs_recopy(key);
                    } else {
                        self.packer.remove_entry(key);
                    }
                    return Err(err);
                }
                self.packer.record_copy();
            }
            Ok(placement.uv_rect)
        })();

        copy_source.cleanup(world);
        result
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

        let existed_before = self.packer.contains_key(key);
        let placement = self.packer.place(key, lut_w, lut_h, stamp)?;

        if placement.needs_copy {
            let sampled = if placement.rect.width == lut_w && placement.rect.height == lut_h {
                values
            } else {
                resample_scalar_grid(&values, lut_w, lut_h, placement.rect.width, placement.rect.height)
            };
            if let Err(err) = self.write_scalar_f16_to_rect(&gpu, placement.rect, &sampled) {
                if existed_before {
                    self.packer.mark_needs_recopy(key);
                } else {
                    self.packer.remove_entry(key);
                }
                return Err(err);
            }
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

    fn execute_cookie_copy(
        &self,
        world: &World,
        gpu: &GpuDevice,
        source: &PreparedCookieCopy,
        rect: AtlasRect,
    ) -> Result<(), CookieAtlasError> {
        match source {
            PreparedCookieCopy::GpuBlit { filters, src_gpu, .. } => {
                self.blit_gpu_texture_to_rect(world, gpu, filters, *src_gpu, rect)
            }
            PreparedCookieCopy::CpuFallback { pixels } => {
                self.write_rgba8_srgb_to_rect(gpu, rect, pixels.width, pixels.height, &pixels.rgba)
            }
        }
    }

    fn blit_gpu_texture_to_rect(
        &self,
        world: &World,
        gpu: &GpuDevice,
        filters: &FilterGpu,
        src_gpu: GpuTextureId,
        rect: AtlasRect,
    ) -> Result<(), CookieAtlasError> {
        let atlas_view = self.view.as_ref().ok_or(CookieAtlasError::GpuUnavailable)?;
        let textures = world
            .get_resource::<TextureStore>()
            .ok_or(CookieAtlasError::GpuUnavailable)?;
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
                let linear = acacia_core::engine::color(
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

enum PreparedCookieCopy {
    GpuBlit {
        filters: FilterGpu,
        src_gpu: GpuTextureId,
        destroy_temp: bool,
    },
    CpuFallback {
        pixels: ResolvedTexturePixels,
    },
}

impl PreparedCookieCopy {
    fn cleanup(&self, world: &mut World) {
        if let Self::GpuBlit {
            src_gpu,
            destroy_temp: true,
            ..
        } = *self
            && let Some(mut textures) = world.get_resource_mut::<TextureStore>()
        {
            let _ = textures.destroy(src_gpu);
        }
    }
}

fn prepare_cookie_copy_source(
    world: &mut World,
    gpu: &GpuDevice,
    texture: TextureRef,
) -> Result<PreparedCookieCopy, CookieAtlasError> {
    if let Some(filters) = try_resolve_filter_gpu(world, gpu) {
        let src_gpu = resolve_sampled(world, texture, TextureColorSpace::Srgb).map_err(map_resolve_err)?;
        let destroy_temp = matches!(texture_ref_parts(texture), TextureRefParts::Texture(_));
        let valid = validate_sampled_cookie_source(world, gpu, src_gpu);
        if let Err(err) = valid {
            if destroy_temp && let Some(mut textures) = world.get_resource_mut::<TextureStore>() {
                let _ = textures.destroy(src_gpu);
            }
            return Err(err);
        }
        return Ok(PreparedCookieCopy::GpuBlit {
            filters,
            src_gpu,
            destroy_temp,
        });
    }

    // Minimal headless/test fallback without FilterGpu: upload RGBA8 pixels directly.
    let pixels = resolve_rgba8_pixels(world, texture, 16_384).map_err(map_resolve_err)?;
    Ok(PreparedCookieCopy::CpuFallback { pixels })
}

fn validate_sampled_cookie_source(
    world: &World,
    gpu: &GpuDevice,
    src_gpu: GpuTextureId,
) -> Result<(), CookieAtlasError> {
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
    Ok(())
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
        TextureRefParts::Texture(id) => inspect_asset(world, id),
        TextureRefParts::RenderTexture(id) => inspect_render_asset(world, texture, id),
        TextureRefParts::RuntimeTexture(bits) => inspect_runtime(world, bits),
        TextureRefParts::RuntimeRenderTexture(bits) => inspect_render(world, bits),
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
    let handle = Handle::<RuntimeRenderTextureEntry>::from_bits(bits).ok_or(CookieAtlasError::Unsupported)?;
    let registry = world
        .get_resource::<RuntimeRenderTextureRegistry>()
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
