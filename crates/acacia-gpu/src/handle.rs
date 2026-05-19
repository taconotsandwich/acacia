use std::marker::PhantomData;

/// A generational handle to a GPU resource. Layout mirrors `acacia_core::Entity`:
/// lower 32 bits = index, upper 32 bits = generation. Generation 0 is reserved
/// for the PLACEHOLDER sentinel.
pub struct Handle<T> {
    bits: u64,
    _marker: PhantomData<fn() -> T>,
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
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Handle")
            .field("index", &self.index())
            .field("generation", &self.generation())
            .finish()
    }
}

impl<T> Handle<T> {
    #[inline]
    pub(crate) fn new(index: u32, generation: u32) -> Self {
        Self {
            bits: (generation as u64) << 32 | index as u64,
            _marker: PhantomData,
        }
    }

    #[inline]
    pub(crate) fn index(self) -> u32 {
        self.bits as u32
    }

    #[inline]
    pub(crate) fn generation(self) -> u32 {
        (self.bits >> 32) as u32
    }

    /// A guaranteed-invalid sentinel. `index = u32::MAX`, `generation = 0`.
    /// No live handle will ever carry generation 0.
    pub const PLACEHOLDER: Self = Self {
        bits: 0x0000_0000_FFFF_FFFF,
        _marker: PhantomData,
    };

    /// Convert the handle to its raw u64 bit representation (for FFI).
    #[inline]
    pub fn to_bits(self) -> u64 {
        self.bits
    }

    /// Reconstruct a handle from its raw u64 bit representation (for FFI).
    ///
    /// # Safety
    ///
    /// The caller must ensure that `bits` was previously obtained from a
    /// `Handle<T>::to_bits()` call with the same `T`.
    #[inline]
    pub unsafe fn from_bits(bits: u64) -> Self {
        Self {
            bits,
            _marker: PhantomData,
        }
    }
}

// -- Type aliases --
// With single-generic SlotMap<T>, Handle<T> carries the stored type directly.
// Type safety comes from the fact that Handle<wgpu::Buffer> cannot be passed
// where Handle<wgpu::Sampler> is expected.

pub type BufferHandle = Handle<wgpu::Buffer>;
pub type TextureHandle = Handle<TextureEntry>;
pub type TextureViewHandle = Handle<wgpu::TextureView>;
pub type SamplerHandle = Handle<wgpu::Sampler>;
pub type ShaderModuleHandle = Handle<wgpu::ShaderModule>;
pub type RenderPipelineHandle = Handle<RenderPipelineEntry>;
pub type ComputePipelineHandle = Handle<ComputePipelineEntry>;
pub type BindGroupHandle = Handle<wgpu::BindGroup>;
pub type BindGroupLayoutHandle = Handle<wgpu::BindGroupLayout>;

// Re-export internal entry types used in handle aliases.
pub use crate::pipeline_cache::{ComputePipelineEntry, RenderPipelineEntry};
pub use crate::texture_store::TextureEntry;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handle_round_trip() {
        let h: BufferHandle = Handle::new(42, 7);
        assert_eq!(h.index(), 42);
        assert_eq!(h.generation(), 7);
    }

    #[test]
    fn handle_round_trip_max_values() {
        let h: TextureHandle = Handle::new(u32::MAX, u32::MAX);
        assert_eq!(h.index(), u32::MAX);
        assert_eq!(h.generation(), u32::MAX);
    }

    #[test]
    fn placeholder_has_generation_zero() {
        assert_eq!(BufferHandle::PLACEHOLDER.generation(), 0);
        assert_eq!(BufferHandle::PLACEHOLDER.index(), u32::MAX);
    }

    #[test]
    fn same_index_different_generation_not_equal() {
        let a: BufferHandle = Handle::new(1, 1);
        let b: BufferHandle = Handle::new(1, 2);
        assert_ne!(a, b);
    }

    #[test]
    fn different_marker_types_are_distinct() {
        let buf: BufferHandle = Handle::new(0, 1);
        let tex: TextureHandle = Handle::new(0, 1);
        // Same bits but different types -- cannot be compared directly.
        // This test just verifies they coexist and have the same bit layout.
        assert_eq!(buf.index(), tex.index());
        assert_eq!(buf.generation(), tex.generation());
    }

    #[test]
    fn handle_is_send_and_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<BufferHandle>();
        assert_send_sync::<TextureHandle>();
        assert_send_sync::<SamplerHandle>();
        assert_send_sync::<ShaderModuleHandle>();
        assert_send_sync::<RenderPipelineHandle>();
        assert_send_sync::<ComputePipelineHandle>();
        assert_send_sync::<BindGroupHandle>();
        assert_send_sync::<BindGroupLayoutHandle>();
    }

    #[test]
    fn handle_debug_format() {
        let h: BufferHandle = Handle::new(5, 3);
        let debug_str = format!("{:?}", h);
        assert!(debug_str.contains("5"));
        assert!(debug_str.contains("3"));
    }

    #[test]
    fn placeholder_not_equal_to_live_handle() {
        let live: BufferHandle = Handle::new(u32::MAX, 1);
        assert_ne!(live, BufferHandle::PLACEHOLDER);
    }
}
