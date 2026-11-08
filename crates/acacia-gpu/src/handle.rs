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
    /// Any bits are sound. A handle is only an index and a generation, and
    /// every `SlotMap` lookup bounds-checks the index and compares the
    /// generation, so bits that name no live entry find nothing. Bits from a
    /// handle of another `T` may still name a live entry here, which is a
    /// logic error, not undefined behavior.
    #[inline]
    pub fn from_bits(bits: u64) -> Self {
        Self {
            bits,
            _marker: PhantomData,
        }
    }
}

// -- Type aliases --
// With single-generic SlotMap<T>, Handle<T> carries the stored type directly.
// Type safety comes from the stored Acacia object type.

pub type BufferHandle = Handle<crate::api::Buffer>;
pub type TextureHandle = Handle<TextureEntry>;
pub type TextureViewHandle = Handle<crate::api::TextureView>;
pub type SamplerHandle = Handle<crate::api::Sampler>;
pub type ShaderModuleHandle = Handle<crate::api::ShaderModule>;
pub type RenderPipelineHandle = Handle<RenderPipelineEntry>;
pub type ComputePipelineHandle = Handle<ComputePipelineEntry>;
pub type BindGroupHandle = Handle<crate::api::BindGroup>;
pub type BindGroupLayoutHandle = Handle<crate::api::BindGroupLayout>;

// Re-export internal entry types used in handle aliases.
pub use crate::pipeline_cache::{ComputePipelineEntry, RenderPipelineEntry};
pub use crate::texture_store::TextureEntry;

#[cfg(test)]
#[path = "tests/handle/mod.rs"]
mod tests;
