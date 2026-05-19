/// A stable UUID-based entity identifier used for serialization, scene files,
/// and cross-system entity references. Unlike [`Entity`] (which is a
/// runtime-only generational index), `EntityId` survives save/load cycles.
pub type EntityId = uuid::Uuid;

/// A 64-bit entity handle. The lower 32 bits hold the index and the upper 32
/// bits hold the generation. Generation values start at 1; generation 0 is
/// reserved for invalid / placeholder entities.
#[derive(
    Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, serde::Serialize, serde::Deserialize,
)]
pub struct Entity(u64);

impl Entity {
    /// Construct an entity from a raw index and generation.
    #[inline]
    pub fn new(index: u32, generation: u32) -> Self {
        Self((generation as u64) << 32 | index as u64)
    }

    /// Return the lower-32-bit index portion.
    #[inline]
    pub fn index(self) -> u32 {
        self.0 as u32
    }

    /// Return the upper-32-bit generation portion.
    #[inline]
    pub fn generation(self) -> u32 {
        (self.0 >> 32) as u32
    }

    /// A guaranteed-invalid sentinel value. `index = u32::MAX`, `generation = 0`.
    /// No live entity will ever carry generation 0.
    pub const PLACEHOLDER: Entity = Entity(0x0000_0000_FFFF_FFFF);
}

/// Opaque identifier for an archetype slot inside the ECS storage tables.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ArchetypeId(pub u32);

impl ArchetypeId {
    /// The empty archetype that every freshly-spawned entity belongs to before
    /// any components are added.
    pub const EMPTY: ArchetypeId = ArchetypeId(0);
}

/// Bookkeeping data stored per-entity inside the entity allocator.
#[derive(Clone, Copy, Debug)]
pub struct EntityMeta {
    pub generation: u32,
    /// True only while this slot currently belongs to a live/reserved entity.
    pub alive: bool,
    pub archetype_id: ArchetypeId,
    /// Row index within the archetype's column storage.
    pub row: u32,
}

impl EntityMeta {
    /// Default value used to pre-fill the meta table before a slot is claimed.
    pub const EMPTY: EntityMeta = EntityMeta {
        generation: 0,
        alive: false,
        archetype_id: ArchetypeId::EMPTY,
        row: 0,
    };
}

#[cfg(test)]
mod proptest_tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn entity_index_generation_proptest(index in 0u32..=u32::MAX, generation in 0u32..=u32::MAX) {
            let entity = Entity::new(index, generation);
            prop_assert_eq!(entity.index(), index);
            prop_assert_eq!(entity.generation(), generation);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entity_round_trip() {
        let e = Entity::new(42, 7);
        assert_eq!(e.index(), 42);
        assert_eq!(e.generation(), 7);
    }

    #[test]
    fn entity_round_trip_max_values() {
        let e = Entity::new(u32::MAX, u32::MAX);
        assert_eq!(e.index(), u32::MAX);
        assert_eq!(e.generation(), u32::MAX);
    }

    #[test]
    fn placeholder_has_generation_zero() {
        assert_eq!(Entity::PLACEHOLDER.generation(), 0);
        assert_eq!(Entity::PLACEHOLDER.index(), u32::MAX);
    }

    #[test]
    fn same_index_different_generation_not_equal() {
        let a = Entity::new(1, 1);
        let b = Entity::new(1, 2);
        assert_ne!(a, b);
    }

    #[test]
    fn placeholder_is_not_a_valid_entity() {
        // A live entity always has generation >= 1, so PLACEHOLDER (gen=0) never
        // collides with a real entity.
        let live = Entity::new(u32::MAX, 1);
        assert_ne!(live, Entity::PLACEHOLDER);
    }
}
