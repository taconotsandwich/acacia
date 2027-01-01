use std::sync::atomic::{AtomicU64, Ordering};

use acacia_ecs::Resource;

use acacia_rhi::{
    Extent3d, GraphicsLimits, Handle, TextureDescriptor, TextureDimension, TextureFormat as RhiTextureFormat,
    TextureUsages,
};

use crate::device::GpuDevice;
use crate::dropped_handles::{DroppedHandles, FinalizeOutcome, FinalizerRouter, RegisteredDroppedHandles};
use crate::engine::{RuntimeRenderTextureState, texture_format_to_rhi};
use crate::handle::GpuTextureId;
use crate::slot_map::SlotMap;
use crate::texture_format::TextureFormat;
use crate::texture_store::TextureStore;

/// A render target texture entry for offscreen rendering.
pub struct RuntimeRenderTextureEntry {
    pub width: u32,
    pub height: u32,
    pub format: TextureFormat,
    pub(crate) state: RuntimeRenderTextureState,
}

/// GPU-backed color target for an offscreen render texture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeRenderTextureTarget {
    pub color_texture: GpuTextureId,
    pub width: u32,
    pub height: u32,
    pub format: RhiTextureFormat,
    pub sample_count: u32,
}

/// Why a render texture call was refused. The variants cross the C ABI by
/// their position, in the order of C# `RuntimeRenderTextureError`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum RuntimeRenderTextureError {
    #[error("a render texture needs a non-zero width and height, not {width}x{height}")]
    ZeroSize { width: u32, height: u32 },
    #[error("{format:?} is not a render texture format")]
    UnsupportedFormat { format: TextureFormat },
    #[error(
        "a {width}x{height} render texture is larger than this device's textures, at most {limit} texels on a side"
    )]
    SideOverLimit { width: u32, height: u32, limit: u32 },
    #[error("{sample_count} is not a supported sample count (expected 1, 2, 4 or 8)")]
    InvalidSampleCount { sample_count: u32 },
    #[error("the render texture handle no longer names a live texture")]
    InvalidHandle,
    /// The world lacks the named resource that render textures need.
    #[error("the world has no {0}, which render textures need")]
    MissingResource(&'static str),
}

static FINALIZERS: FinalizerRouter<RuntimeRenderTextureEntry> = FinalizerRouter::new();

/// Registry for render textures, backed by a generational slot map.
pub struct RuntimeRenderTextureRegistry {
    targets: SlotMap<RuntimeRenderTextureEntry>,
    dropped: RegisteredDroppedHandles<RuntimeRenderTextureEntry>,
    limits: GraphicsLimits,
}

impl Resource for RuntimeRenderTextureRegistry {}

impl RuntimeRenderTextureRegistry {
    pub fn new() -> Self {
        Self::with_limits(GraphicsLimits::default())
    }

    /// Create a registry whose default creation checks use `limits`.
    pub fn with_limits(limits: GraphicsLimits) -> Self {
        let (dropped, first_gen, last_gen) = FINALIZERS.register();
        Self {
            targets: SlotMap::with_generation_range("runtime_render_texture", first_gen, last_gen),
            dropped,
            limits,
        }
    }

    /// The device limits used when creating textures without passing explicit limits.
    pub fn limits(&self) -> &GraphicsLimits {
        &self.limits
    }

    /// The list an owner that cannot reach the registry pushes its handle onto
    /// as it drops; `GpuPlugin` destroys those entries in `PostRender`.
    pub fn dropped_handles(&self) -> DroppedHandles<RuntimeRenderTextureEntry> {
        self.dropped.handles()
    }

    /// Queue `handle` for destruction on the registry that created it, safe to
    /// call from threads with no bound world (such as the CLR finalizer thread).
    pub fn queue_finalized(handle: Handle<RuntimeRenderTextureEntry>) -> FinalizeOutcome {
        FINALIZERS.queue_drop(handle)
    }

    /// Create a new render texture. Returns `None` if width or height is zero,
    /// a side is past [`GraphicsLimits::default`], which every device holds,
    /// or the format is not supported for render textures.
    pub fn create(
        &mut self,
        width: u32,
        height: u32,
        format: TextureFormat,
    ) -> Option<Handle<RuntimeRenderTextureEntry>> {
        self.insert_checked(
            width,
            height,
            format,
            1,
            GraphicsLimits::default().max_texture_dimension_2d,
        )
        .ok()
    }

    /// Create a render texture, validating size, format, `sample_count` and
    /// this registry's limits before inserting an entry.
    pub fn create_checked(
        &mut self,
        width: u32,
        height: u32,
        format: TextureFormat,
        sample_count: u32,
    ) -> Result<Handle<RuntimeRenderTextureEntry>, RuntimeRenderTextureError> {
        self.insert_checked(
            width,
            height,
            format,
            sample_count,
            self.limits.max_texture_dimension_2d,
        )
    }

    /// Create a render texture whose sides are at most `limit` texels.
    fn insert_checked(
        &mut self,
        width: u32,
        height: u32,
        format: TextureFormat,
        sample_count: u32,
        limit: u32,
    ) -> Result<Handle<RuntimeRenderTextureEntry>, RuntimeRenderTextureError> {
        if width == 0 || height == 0 {
            return Err(RuntimeRenderTextureError::ZeroSize { width, height });
        }
        if !format.supports_render_texture() {
            return Err(RuntimeRenderTextureError::UnsupportedFormat { format });
        }
        if width > limit || height > limit {
            return Err(RuntimeRenderTextureError::SideOverLimit { width, height, limit });
        }
        if !matches!(sample_count, 1 | 2 | 4 | 8) {
            return Err(RuntimeRenderTextureError::InvalidSampleCount { sample_count });
        }
        let rt = RuntimeRenderTextureEntry {
            width,
            height,
            format,
            state: RuntimeRenderTextureState {
                sample_count,
                color_texture: None,
                depth_texture: None,
                gpu_backing: None,
                revision: AtomicU64::new(1),
            },
        };
        Ok(self.targets.insert(rt))
    }

    /// Create a render texture and allocate its GPU color target immediately.
    /// Refuses what [`Self::create_checked`] does, with each side checked
    /// against `gpu`'s limit instead.
    pub fn create_with_gpu(
        &mut self,
        width: u32,
        height: u32,
        format: TextureFormat,
        gpu: &GpuDevice,
        textures: &mut TextureStore,
    ) -> Result<Handle<RuntimeRenderTextureEntry>, RuntimeRenderTextureError> {
        let limit = gpu.limits().max_texture_dimension_2d;
        let handle = self.insert_checked(width, height, format, 1, limit)?;
        if self.ensure_gpu_target(handle, gpu, textures).is_none() {
            let _ = self.targets.remove(handle);
            return Err(RuntimeRenderTextureError::SideOverLimit { width, height, limit });
        }
        Ok(handle)
    }

    /// Destroy a render texture, returning `true` if it existed.
    ///
    /// Returns `false` for GPU-backed render textures. Use
    /// [`Self::destroy_with_gpu_textures`] when a `TextureStore` is available.
    pub fn destroy(&mut self, handle: Handle<RuntimeRenderTextureEntry>) -> bool {
        let Ok(rt) = self.targets.get(handle) else {
            return false;
        };
        if rt.state.color_texture.is_some() || rt.state.depth_texture.is_some() {
            return false;
        }
        self.targets.remove(handle).is_ok()
    }

    /// Destroy a render texture and its GPU backing textures, if any.
    pub fn destroy_with_gpu_textures(
        &mut self,
        handle: Handle<RuntimeRenderTextureEntry>,
        textures: &mut TextureStore,
    ) -> bool {
        let Some(gpu_textures) = self.remove_entry(handle) else {
            return false;
        };
        for gpu_texture in gpu_textures.into_iter().flatten() {
            let _ = textures.destroy(gpu_texture);
        }
        true
    }

    pub(crate) fn remove_entry(
        &mut self,
        handle: Handle<RuntimeRenderTextureEntry>,
    ) -> Option<[Option<GpuTextureId>; 2]> {
        let rt = self.targets.remove(handle).ok()?;
        Some([rt.state.color_texture, rt.state.depth_texture])
    }

    /// Ensure this render texture has a GPU color attachment. `None` when
    /// `gpu` cannot hold a texture that large, as the store panics on a size
    /// it refuses.
    pub fn ensure_gpu_target(
        &mut self,
        handle: Handle<RuntimeRenderTextureEntry>,
        gpu: &GpuDevice,
        textures: &mut TextureStore,
    ) -> Option<RuntimeRenderTextureTarget> {
        let rt = self.targets.get_mut(handle).ok()?;
        let color_texture = match rt.state.color_texture {
            Some(color_texture) => color_texture,
            None => {
                let limit = gpu.limits().max_texture_dimension_2d;
                if rt.width > limit || rt.height > limit {
                    return None;
                }
                // A multisampled texture cannot take part in a buffer-texture
                // copy, so it must not ask for the copy usages.
                let mut usage = TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING;
                if rt.state.sample_count == 1 {
                    usage |= TextureUsages::COPY_SRC | TextureUsages::COPY_DST;
                    if crate::engine::texture_format_supports_storage(rt.format) {
                        usage |= TextureUsages::STORAGE_BINDING;
                    }
                }
                let color_texture = textures.create(
                    gpu,
                    &TextureDescriptor::new(
                        Extent3d {
                            width: rt.width,
                            height: rt.height,
                            depth_or_array_layers: 1,
                        },
                        TextureDimension::D2,
                        texture_format_to_rhi(rt.format),
                        usage,
                    )
                    .with_sample_count(rt.state.sample_count)
                    .with_label("render_texture_color"),
                );
                rt.state.color_texture = Some(color_texture);
                color_texture
            }
        };
        if rt.state.gpu_backing.is_none()
            && let Ok(texture) = textures.texture(color_texture)
        {
            rt.state.gpu_backing = Some((gpu.clone(), texture.clone()));
        }

        Some(RuntimeRenderTextureTarget {
            color_texture,
            width: rt.width,
            height: rt.height,
            format: texture_format_to_rhi(rt.format),
            sample_count: rt.state.sample_count,
        })
    }

    /// Get an immutable reference to a render texture.
    pub fn get(&self, handle: Handle<RuntimeRenderTextureEntry>) -> Option<&RuntimeRenderTextureEntry> {
        self.targets.get(handle).ok()
    }

    /// Get a mutable reference to a render texture.
    #[allow(dead_code)]
    pub fn get_mut(&mut self, handle: Handle<RuntimeRenderTextureEntry>) -> Option<&mut RuntimeRenderTextureEntry> {
        self.targets.get_mut(handle).ok()
    }

    /// Monotonic revision stamp bumped whenever a pass, blit, or compute
    /// storage write updates this render texture.
    pub fn revision(&self, handle: Handle<RuntimeRenderTextureEntry>) -> Option<u64> {
        self.targets
            .get(handle)
            .ok()
            .map(|entry| entry.state.revision.load(Ordering::Relaxed))
    }

    /// Record that the render texture's contents changed.
    pub fn mark_written(&mut self, handle: Handle<RuntimeRenderTextureEntry>) -> bool {
        self.mark_written_shared(handle)
    }

    /// Record a write through a shared registry reference (used by render-graph
    /// compute dispatches writing directly to a bound render texture).
    #[cfg_attr(not(feature = "compute"), allow(dead_code))]
    pub(crate) fn mark_written_shared(&self, handle: Handle<RuntimeRenderTextureEntry>) -> bool {
        let Ok(entry) = self.targets.get(handle) else {
            return false;
        };
        entry.state.revision.fetch_add(1, Ordering::Relaxed);
        true
    }
}

impl Default for RuntimeRenderTextureRegistry {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "tests/runtime_render_texture/mod.rs"]
mod tests;
