use std::marker::PhantomData;

/// A typed generational reference to a backend-owned object.
///
/// The lower 32 bits are the slot index and the upper 32 bits are the
/// generation. Generation zero is reserved, including for [`Handle::PLACEHOLDER`].
#[repr(transparent)]
pub struct Handle<T> {
    bits: u64,
    marker: PhantomData<fn() -> T>,
}

impl<T> Clone for Handle<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Handle<T> {}

impl<T> PartialEq for Handle<T> {
    fn eq(&self, other: &Self) -> bool {
        self.bits == other.bits
    }
}

impl<T> Eq for Handle<T> {}

impl<T> std::hash::Hash for Handle<T> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.bits.hash(state);
    }
}

impl<T> std::fmt::Debug for Handle<T> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Handle")
            .field("index", &self.index())
            .field("generation", &self.generation())
            .finish()
    }
}

impl<T> Handle<T> {
    /// A guaranteed-invalid value used where an API requires a sentinel.
    pub const PLACEHOLDER: Self = Self::from_bits_unchecked(0x0000_0000_FFFF_FFFF);

    /// Creates a live handle from a slot and generation.
    ///
    /// Backend object tables are responsible for incrementing generations.
    #[must_use]
    pub const fn from_parts(index: u32, generation: u32) -> Option<Self> {
        if generation == 0 {
            None
        } else {
            Some(Self::from_bits_unchecked(
                ((generation as u64) << 32) | index as u64,
            ))
        }
    }

    /// Reconstructs a handle received across a trusted FFI or package boundary.
    #[must_use]
    pub const fn from_bits(bits: u64) -> Option<Self> {
        if bits >> 32 == 0 {
            None
        } else {
            Some(Self::from_bits_unchecked(bits))
        }
    }

    #[must_use]
    pub const fn to_bits(self) -> u64 {
        self.bits
    }

    #[must_use]
    pub const fn index(self) -> u32 {
        self.bits as u32
    }

    #[must_use]
    pub const fn generation(self) -> u32 {
        (self.bits >> 32) as u32
    }

    #[must_use]
    pub const fn is_live(self) -> bool {
        self.generation() != 0
    }

    const fn from_bits_unchecked(bits: u64) -> Self {
        Self {
            bits,
            marker: PhantomData,
        }
    }
}

pub enum Buffer {}
pub enum Texture {}
pub enum TextureView {}
pub enum Sampler {}
pub enum Shader {}
pub enum RenderPipeline {}
pub enum ComputePipeline {}
pub enum BindGroup {}
pub enum BindGroupLayout {}
pub enum QuerySet {}
pub enum Surface {}
pub enum SurfaceFrame {}

pub type BufferHandle = Handle<Buffer>;
pub type TextureHandle = Handle<Texture>;
pub type TextureViewHandle = Handle<TextureView>;
pub type SamplerHandle = Handle<Sampler>;
pub type ShaderHandle = Handle<Shader>;
pub type RenderPipelineHandle = Handle<RenderPipeline>;
pub type ComputePipelineHandle = Handle<ComputePipeline>;
pub type BindGroupHandle = Handle<BindGroup>;
pub type BindGroupLayoutHandle = Handle<BindGroupLayout>;
pub type QuerySetHandle = Handle<QuerySet>;
pub type SurfaceHandle = Handle<Surface>;
pub type SurfaceFrameHandle = Handle<SurfaceFrame>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ObjectKind {
    Buffer,
    Texture,
    TextureView,
    Sampler,
    Shader,
    RenderPipeline,
    ComputePipeline,
    BindGroup,
    BindGroupLayout,
    QuerySet,
    Surface,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ObjectHandle {
    Buffer(BufferHandle),
    Texture(TextureHandle),
    TextureView(TextureViewHandle),
    Sampler(SamplerHandle),
    Shader(ShaderHandle),
    RenderPipeline(RenderPipelineHandle),
    ComputePipeline(ComputePipelineHandle),
    BindGroup(BindGroupHandle),
    BindGroupLayout(BindGroupLayoutHandle),
    QuerySet(QuerySetHandle),
    Surface(SurfaceHandle),
}

impl ObjectHandle {
    #[must_use]
    pub const fn kind(self) -> ObjectKind {
        match self {
            Self::Buffer(_) => ObjectKind::Buffer,
            Self::Texture(_) => ObjectKind::Texture,
            Self::TextureView(_) => ObjectKind::TextureView,
            Self::Sampler(_) => ObjectKind::Sampler,
            Self::Shader(_) => ObjectKind::Shader,
            Self::RenderPipeline(_) => ObjectKind::RenderPipeline,
            Self::ComputePipeline(_) => ObjectKind::ComputePipeline,
            Self::BindGroup(_) => ObjectKind::BindGroup,
            Self::BindGroupLayout(_) => ObjectKind::BindGroupLayout,
            Self::QuerySet(_) => ObjectKind::QuerySet,
            Self::Surface(_) => ObjectKind::Surface,
        }
    }

    #[must_use]
    pub const fn bits(self) -> u64 {
        match self {
            Self::Buffer(value) => value.to_bits(),
            Self::Texture(value) => value.to_bits(),
            Self::TextureView(value) => value.to_bits(),
            Self::Sampler(value) => value.to_bits(),
            Self::Shader(value) => value.to_bits(),
            Self::RenderPipeline(value) => value.to_bits(),
            Self::ComputePipeline(value) => value.to_bits(),
            Self::BindGroup(value) => value.to_bits(),
            Self::BindGroupLayout(value) => value.to_bits(),
            Self::QuerySet(value) => value.to_bits(),
            Self::Surface(value) => value.to_bits(),
        }
    }

    #[must_use]
    pub const fn is_live(self) -> bool {
        self.bits() >> 32 != 0
    }
}

#[cfg(test)]
mod tests {
    use super::{BufferHandle, TextureHandle};

    #[test]
    fn handle_parts_round_trip() {
        let handle = BufferHandle::from_parts(42, 7).expect("generation is live");
        assert_eq!(handle.index(), 42);
        assert_eq!(handle.generation(), 7);
        assert_eq!(BufferHandle::from_bits(handle.to_bits()), Some(handle));
    }

    #[test]
    fn generation_zero_is_not_live() {
        assert!(BufferHandle::from_parts(1, 0).is_none());
        assert!(BufferHandle::from_bits(1).is_none());
        assert_eq!(BufferHandle::PLACEHOLDER.generation(), 0);
    }

    #[test]
    fn marker_types_do_not_change_layout() {
        let buffer = BufferHandle::from_parts(3, 2).expect("generation is live");
        let texture = TextureHandle::from_parts(3, 2).expect("generation is live");
        assert_eq!(buffer.to_bits(), texture.to_bits());
        assert_eq!(std::mem::size_of::<BufferHandle>(), 8);
        assert_eq!(std::mem::size_of::<TextureHandle>(), 8);
    }
}
