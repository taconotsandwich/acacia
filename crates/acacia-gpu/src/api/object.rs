use std::ops::{Bound, RangeBounds};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use acacia_rhi::{ObjectHandle, RhiDevice};

use acacia_rhi::{BindGroupLayoutEntry, BufferUsages, TextureDimension, TextureFormat, TextureUsages};

struct ObjectRef<H: Copy> {
    raw: H,
    owner: Arc<dyn RhiDevice>,
    object: fn(H) -> ObjectHandle,
    destroy_on_drop: bool,
    destroyed: AtomicBool,
}

impl<H: Copy> ObjectRef<H> {
    fn new(raw: H, owner: Arc<dyn RhiDevice>, object: fn(H) -> ObjectHandle, destroy_on_drop: bool) -> Arc<Self> {
        Arc::new(Self {
            raw,
            owner,
            object,
            destroy_on_drop,
            destroyed: AtomicBool::new(false),
        })
    }

    fn destroy(&self) {
        if !self.destroyed.swap(true, Ordering::AcqRel) {
            let _ = self.owner.destroy((self.object)(self.raw));
        }
    }
}

impl<H: Copy> Drop for ObjectRef<H> {
    fn drop(&mut self) {
        if self.destroy_on_drop && !*self.destroyed.get_mut() {
            let _ = self.owner.destroy((self.object)(self.raw));
        }
    }
}

macro_rules! simple_object {
    ($name:ident, $handle:ty, $variant:path) => {
        #[derive(Clone)]
        pub struct $name {
            inner: Arc<ObjectRef<$handle>>,
        }

        impl $name {
            pub(crate) fn new(raw: $handle, owner: Arc<dyn RhiDevice>) -> Self {
                Self {
                    inner: ObjectRef::new(raw, owner, $variant, true),
                }
            }

            pub(crate) fn raw(&self) -> $handle {
                self.inner.raw
            }

            pub fn destroy(&self) {
                self.inner.destroy();
            }
        }

        impl std::fmt::Debug for $name {
            fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter
                    .debug_tuple(stringify!($name))
                    .field(&self.inner.raw)
                    .finish()
            }
        }

        impl PartialEq for $name {
            fn eq(&self, other: &Self) -> bool {
                Arc::ptr_eq(&self.inner, &other.inner)
            }
        }

        impl Eq for $name {}
    };
}

#[derive(Clone)]
pub struct Buffer {
    inner: Arc<ObjectRef<acacia_rhi::BufferHandle>>,
    size: u64,
    usage: BufferUsages,
}

impl Buffer {
    pub(crate) fn new(
        raw: acacia_rhi::BufferHandle,
        owner: Arc<dyn RhiDevice>,
        size: u64,
        usage: BufferUsages,
    ) -> Self {
        Self {
            inner: ObjectRef::new(raw, owner, ObjectHandle::Buffer, true),
            size,
            usage,
        }
    }

    #[must_use]
    pub fn size(&self) -> u64 {
        self.size
    }

    #[must_use]
    pub fn usage(&self) -> BufferUsages {
        self.usage
    }

    #[must_use]
    pub fn slice(&self, bounds: impl RangeBounds<u64>) -> BufferSlice<'_> {
        let start = match bounds.start_bound() {
            Bound::Included(value) => *value,
            Bound::Excluded(value) => value.saturating_add(1),
            Bound::Unbounded => 0,
        };
        let end = match bounds.end_bound() {
            Bound::Included(value) => value.saturating_add(1),
            Bound::Excluded(value) => *value,
            Bound::Unbounded => self.size,
        };
        assert!(start <= end && end <= self.size, "buffer slice is out of bounds");
        BufferSlice {
            buffer: self,
            offset: start,
            size: (end != self.size).then_some(end - start),
        }
    }

    #[must_use]
    pub fn as_entire_binding(&self) -> super::BindingResource<'_> {
        super::BindingResource::Buffer(super::BufferBinding {
            buffer: self,
            offset: 0,
            size: None,
        })
    }

    pub fn destroy(&self) {
        self.inner.destroy();
    }

    pub(crate) fn raw(&self) -> acacia_rhi::BufferHandle {
        self.inner.raw
    }
}

impl std::fmt::Debug for Buffer {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Buffer")
            .field("raw", &self.inner.raw)
            .field("size", &self.size)
            .field("usage", &self.usage)
            .finish()
    }
}

pub struct BufferSlice<'a> {
    pub(crate) buffer: &'a Buffer,
    pub(crate) offset: u64,
    pub(crate) size: Option<u64>,
}

impl BufferSlice<'_> {
    pub(crate) fn raw(&self) -> acacia_rhi::BufferSlice {
        acacia_rhi::BufferSlice {
            buffer: self.buffer.raw(),
            offset: self.offset,
            size: self.size,
        }
    }
}

#[derive(Clone)]
pub struct Texture {
    inner: Arc<ObjectRef<acacia_rhi::TextureHandle>>,
    size: acacia_rhi::Extent3d,
    mip_level_count: u32,
    sample_count: u32,
    dimension: TextureDimension,
    format: TextureFormat,
    usage: TextureUsages,
}

impl Texture {
    pub(crate) fn shares_device_with(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.inner.owner, &other.inner.owner)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        raw: acacia_rhi::TextureHandle,
        owner: Arc<dyn RhiDevice>,
        size: acacia_rhi::Extent3d,
        mip_level_count: u32,
        sample_count: u32,
        dimension: TextureDimension,
        format: TextureFormat,
        usage: TextureUsages,
    ) -> Self {
        Self::from_raw(
            raw,
            owner,
            size,
            mip_level_count,
            sample_count,
            dimension,
            format,
            usage,
            true,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn from_surface(
        raw: acacia_rhi::TextureHandle,
        owner: Arc<dyn RhiDevice>,
        size: acacia_rhi::Extent3d,
        format: TextureFormat,
        usage: TextureUsages,
    ) -> Self {
        Self::from_raw(raw, owner, size, 1, 1, TextureDimension::D2, format, usage, false)
    }

    #[allow(clippy::too_many_arguments)]
    fn from_raw(
        raw: acacia_rhi::TextureHandle,
        owner: Arc<dyn RhiDevice>,
        size: acacia_rhi::Extent3d,
        mip_level_count: u32,
        sample_count: u32,
        dimension: TextureDimension,
        format: TextureFormat,
        usage: TextureUsages,
        destroy_on_drop: bool,
    ) -> Self {
        Self {
            inner: ObjectRef::new(raw, owner, ObjectHandle::Texture, destroy_on_drop),
            size,
            mip_level_count,
            sample_count,
            dimension,
            format,
            usage,
        }
    }

    #[must_use]
    #[doc(hidden)]
    pub fn create_view(&self, descriptor: &acacia_rhi::TextureViewDescriptor) -> TextureView {
        let raw = self
            .inner
            .owner
            .create_texture_view(self.inner.raw, descriptor)
            .expect("Acacia RHI rejected a texture view descriptor");
        TextureView::new(raw, self.inner.owner.clone(), self.clone())
    }

    #[must_use]
    #[doc(hidden)]
    pub fn size(&self) -> acacia_rhi::Extent3d {
        self.size
    }

    #[must_use]
    pub fn width(&self) -> u32 {
        self.size.width
    }

    #[must_use]
    pub fn height(&self) -> u32 {
        self.size.height
    }

    #[must_use]
    #[doc(hidden)]
    pub fn format(&self) -> TextureFormat {
        self.format
    }

    #[must_use]
    #[doc(hidden)]
    pub fn usage(&self) -> TextureUsages {
        self.usage
    }

    #[must_use]
    pub fn mip_level_count(&self) -> u32 {
        self.mip_level_count
    }

    #[must_use]
    #[doc(hidden)]
    pub fn sample_count(&self) -> u32 {
        self.sample_count
    }

    #[must_use]
    #[doc(hidden)]
    pub fn dimension(&self) -> TextureDimension {
        self.dimension
    }

    #[doc(hidden)]
    pub fn destroy(&self) {
        self.inner.destroy();
    }

    /// Returns the underlying RHI handle for backend interop.
    #[doc(hidden)]
    pub fn raw(&self) -> acacia_rhi::TextureHandle {
        self.inner.raw
    }
}

impl std::fmt::Debug for Texture {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Texture")
            .field("raw", &self.inner.raw)
            .field("size", &self.size)
            .field("format", &self.format)
            .finish()
    }
}

impl PartialEq for Texture {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.inner, &other.inner)
    }
}

impl Eq for Texture {}

#[derive(Clone)]
pub struct TextureView {
    inner: Arc<ObjectRef<acacia_rhi::TextureViewHandle>>,
    texture: Texture,
}

impl TextureView {
    fn new(raw: acacia_rhi::TextureViewHandle, owner: Arc<dyn RhiDevice>, texture: Texture) -> Self {
        Self {
            inner: ObjectRef::new(raw, owner, ObjectHandle::TextureView, true),
            texture,
        }
    }

    pub fn destroy(&self) {
        self.inner.destroy();
    }

    pub(crate) fn raw(&self) -> acacia_rhi::TextureViewHandle {
        self.inner.raw
    }

    pub(crate) fn texture(&self) -> &Texture {
        &self.texture
    }

    pub(crate) fn texture_raw(&self) -> acacia_rhi::TextureHandle {
        self.texture.raw()
    }
}

impl std::fmt::Debug for TextureView {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("TextureView")
            .field("raw", &self.inner.raw)
            .field("texture", &self.texture.inner.raw)
            .finish()
    }
}

simple_object!(Sampler, acacia_rhi::SamplerHandle, ObjectHandle::Sampler);
#[derive(Clone)]
pub struct BindGroupLayout {
    inner: Arc<ObjectRef<acacia_rhi::BindGroupLayoutHandle>>,
    destroyed: Arc<AtomicBool>,
    pub(crate) entries: Arc<[BindGroupLayoutEntry]>,
}

impl BindGroupLayout {
    pub(crate) fn new(
        raw: acacia_rhi::BindGroupLayoutHandle,
        owner: Arc<dyn RhiDevice>,
        entries: &[BindGroupLayoutEntry],
    ) -> Self {
        let mut entries = entries.to_vec();
        entries.sort_by_key(|entry| entry.binding);
        Self {
            inner: ObjectRef::new(raw, owner, ObjectHandle::BindGroupLayout, true),
            destroyed: Arc::new(AtomicBool::new(false)),
            entries: entries.into(),
        }
    }
    pub(crate) fn alias(&self) -> Self {
        Self {
            inner: self.inner.clone(),
            destroyed: Arc::new(AtomicBool::new(false)),
            entries: self.entries.clone(),
        }
    }
    pub(crate) fn raw(&self) -> acacia_rhi::BindGroupLayoutHandle {
        if self.is_destroyed() {
            acacia_rhi::BindGroupLayoutHandle::PLACEHOLDER
        } else {
            self.inner.raw
        }
    }
    pub fn destroy(&self) {
        self.destroyed.store(true, Ordering::Release);
    }
}

impl std::fmt::Debug for BindGroupLayout {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("BindGroupLayout").field(&self.inner.raw).finish()
    }
}
impl PartialEq for BindGroupLayout {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.destroyed, &other.destroyed)
    }
}
impl Eq for BindGroupLayout {}

pub(crate) enum BindGroupResource {
    Buffer { _buffer: Buffer },
    Sampler { _sampler: Sampler },
    TextureView { _view: TextureView },
}

#[derive(Clone)]
pub struct BindGroup {
    inner: Arc<ObjectRef<acacia_rhi::BindGroupHandle>>,
    _layout: BindGroupLayout,
    _resources: Arc<[BindGroupResource]>,
}

impl BindGroup {
    pub(crate) fn new(
        raw: acacia_rhi::BindGroupHandle,
        owner: Arc<dyn RhiDevice>,
        layout: BindGroupLayout,
        resources: Vec<BindGroupResource>,
    ) -> Self {
        Self {
            inner: ObjectRef::new(raw, owner, ObjectHandle::BindGroup, true),
            _layout: layout,
            _resources: resources.into(),
        }
    }

    pub(crate) fn raw(&self) -> acacia_rhi::BindGroupHandle {
        self.inner.raw
    }

    pub fn destroy(&self) {
        self.inner.destroy();
    }
}

impl std::fmt::Debug for BindGroup {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_tuple("BindGroup").field(&self.inner.raw).finish()
    }
}

impl PartialEq for BindGroup {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.inner, &other.inner)
    }
}

impl Eq for BindGroup {}

mod cached;
pub use cached::{ComputePipeline, RenderPipeline};
simple_object!(QuerySet, acacia_rhi::QuerySetHandle, ObjectHandle::QuerySet);
impl BindGroupLayout {
    pub(crate) fn is_destroyed(&self) -> bool {
        self.destroyed.load(Ordering::Acquire)
    }
}

#[derive(Clone)]
pub struct PipelineLayout {
    pub(crate) bind_group_layouts: Vec<acacia_rhi::BindGroupLayoutHandle>,
    pub(crate) immediate_size: u32,
    pub(crate) retained: Vec<BindGroupLayout>,
}

impl std::fmt::Debug for PipelineLayout {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PipelineLayout")
            .field("bind_group_layouts", &self.bind_group_layouts)
            .field("immediate_size", &self.immediate_size)
            .finish()
    }
}

mod shader;
pub use shader::ShaderModule;
pub(crate) use shader::WeakShaderModule;

impl BindGroupLayout {
    pub(crate) fn on_device(&self, gpu: &crate::GpuDevice) -> bool {
        !self.is_destroyed() && Arc::ptr_eq(&self.inner.owner, gpu.raw_device())
    }
}

#[cfg(test)]
#[path = "../tests/api/object.rs"]
mod tests;
