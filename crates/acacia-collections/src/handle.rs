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
    pub fn into_raw_parts(self) -> (u32, u32) {
        (self.index, self.generation)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn spatial_handle_roundtrip() {
        let h = SpatialHandle::new(42, 7);
        assert_eq!(h.index(), 42);
        assert_eq!(h.generation(), 7);
    }

    #[test]
    fn bvh_handle_roundtrip() {
        let h = BvhHandle::new(99, 3);
        assert_eq!(h.index(), 99);
        assert_eq!(h.generation(), 3);
    }

    #[test]
    fn spatial_handle_equality_and_hash() {
        let a = SpatialHandle::new(1, 2);
        let b = SpatialHandle::new(1, 2);
        assert_eq!(a, b);

        let mut map = HashMap::new();
        map.insert(a, "value");
        assert_eq!(map.get(&b), Some(&"value"));
    }

    #[test]
    fn bvh_handle_equality_and_hash() {
        let a = BvhHandle::new(5, 1);
        let b = BvhHandle::new(5, 1);
        assert_eq!(a, b);

        let mut map = HashMap::new();
        map.insert(a, "value");
        assert_eq!(map.get(&b), Some(&"value"));
    }

    #[test]
    fn handles_differ_by_generation() {
        let a = SpatialHandle::new(1, 0);
        let b = SpatialHandle::new(1, 1);
        assert_ne!(a, b);
    }

    #[test]
    fn handles_differ_by_index() {
        let a = SpatialHandle::new(0, 5);
        let b = SpatialHandle::new(1, 5);
        assert_ne!(a, b);
    }

    #[test]
    fn raw_parts_round_trip() {
        let s = SpatialHandle::from_raw_parts(12, 34);
        assert_eq!(s.into_raw_parts(), (12, 34));

        let b = BvhHandle::from_raw_parts(56, 78);
        assert_eq!(b.into_raw_parts(), (56, 78));
    }
}
