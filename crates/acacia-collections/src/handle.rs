/// The generation of a slot that holds its first element. A handle never
/// carries generation 0, so an all-zero handle of the C ABI names nothing.
pub(crate) const FIRST_GENERATION: u32 = 1;

/// The generation a slot takes when its next element moves in: never 0, also
/// after the counter wraps.
pub(crate) fn next_generation(generation: u32) -> u32 {
    generation.checked_add(1).unwrap_or(FIRST_GENERATION)
}

/// A stable handle to an element in a `SpatialMap2D` or `SpatialMap3D`.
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

    /// Reconstruct a handle from its raw `(index, generation)` parts.
    pub(crate) fn from_raw_parts(index: u32, generation: u32) -> Self {
        Self { index, generation }
    }

    pub(crate) fn index(&self) -> u32 {
        self.index
    }

    pub(crate) fn generation(&self) -> u32 {
        self.generation
    }

    /// Decompose a handle into its raw `(index, generation)` parts.
    pub(crate) fn into_raw_parts(self) -> (u32, u32) {
        (self.index, self.generation)
    }
}

/// A stable handle to an element in a `BvhTree2D` or `BvhTree3D`.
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

    /// Reconstruct a handle from its raw `(index, generation)` parts.
    pub(crate) fn from_raw_parts(index: u32, generation: u32) -> Self {
        Self { index, generation }
    }

    pub(crate) fn index(&self) -> u32 {
        self.index
    }

    pub(crate) fn generation(&self) -> u32 {
        self.generation
    }

    /// Decompose a handle into its raw `(index, generation)` parts.
    pub(crate) fn into_raw_parts(self) -> (u32, u32) {
        (self.index, self.generation)
    }
}

#[cfg(test)]
#[path = "tests/handle/mod.rs"]
mod tests;
