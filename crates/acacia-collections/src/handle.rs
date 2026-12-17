/// A stable handle to an element in a `SpatialMap`.
///
/// Handles are generational: when an element is removed and its slot is later
/// reused, the slot's generation is bumped. A lookup with a stale handle
/// detects the mismatch and yields `None` rather than aliasing the new
/// occupant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SpatialHandle {
    index: u32,
    generation: u32,
}

impl SpatialHandle {
    pub(crate) fn new(index: u32, generation: u32) -> Self {
        Self { index, generation }
    }

    /// Reconstruct a handle from its raw `(index, generation)` parts. Intended
    /// for FFI marshaling; do not use to fabricate arbitrary handles in
    /// safe Rust code.
    #[doc(hidden)]
    pub fn from_raw_parts(index: u32, generation: u32) -> Self {
        Self { index, generation }
    }

    pub(crate) fn index(&self) -> u32 {
        self.index
    }

    pub(crate) fn generation(&self) -> u32 {
        self.generation
    }

    /// Decompose a handle into its raw `(index, generation)` parts. Intended
    /// for FFI marshaling.
    #[doc(hidden)]
    pub fn into_raw_parts(self) -> (u32, u32) {
        (self.index, self.generation)
    }
}

/// A stable handle to an element in a `BvhTree`.
///
/// Distinct from `SpatialHandle` so the type system prevents using a handle
/// from one container with another. Generational semantics match
/// `SpatialHandle`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BvhHandle {
    index: u32,
    generation: u32,
}

impl BvhHandle {
    pub(crate) fn new(index: u32, generation: u32) -> Self {
        Self { index, generation }
    }

    /// Reconstruct a handle from its raw `(index, generation)` parts. Intended
    /// for FFI marshaling; do not use to fabricate arbitrary handles in
    /// safe Rust code.
    #[doc(hidden)]
    pub fn from_raw_parts(index: u32, generation: u32) -> Self {
        Self { index, generation }
    }

    pub(crate) fn index(&self) -> u32 {
        self.index
    }

    pub(crate) fn generation(&self) -> u32 {
        self.generation
    }

    /// Decompose a handle into its raw `(index, generation)` parts. Intended
    /// for FFI marshaling.
    #[doc(hidden)]
    pub fn into_raw_parts(self) -> (u32, u32) {
        (self.index, self.generation)
    }
}

#[cfg(test)]
#[path = "tests/handle/mod.rs"]
mod tests;
