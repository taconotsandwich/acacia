/// A stable UUID-based entity identifier used for serialization, scene files,
/// and cross-system entity references. Unlike [`Entity`] (which is a
/// runtime-only generational index), `EntityId` survives save/load cycles.
pub type EntityId = uuid::Uuid;

/// A 64-bit entity handle. The lower 32 bits hold the index and the upper 32
/// bits hold the generation. Generation values start at 1; generation 0 is
/// reserved for invalid / placeholder entities.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, serde::Serialize, serde::Deserialize)]
pub struct Entity(u64);

/// The parts an [`Entity`] packs, for the engine code that allocates entities,
/// stores them by index or carries them over a wire. Scripts only receive
/// entities.
pub trait EntityBits: Copy {
    /// A guaranteed-invalid sentinel value. `index = u32::MAX`, `generation = 0`.
    /// No live entity will ever carry generation 0.
    const PLACEHOLDER: Self;

    /// Construct an entity from a raw index and generation.
    fn new(index: u32, generation: u32) -> Self;

    /// Return the lower-32-bit index portion.
    fn index(self) -> u32;

    /// Return the upper-32-bit generation portion.
    fn generation(self) -> u32;
}

impl EntityBits for Entity {
    const PLACEHOLDER: Self = Self(0x0000_0000_FFFF_FFFF);

    #[inline]
    fn new(index: u32, generation: u32) -> Self {
        Self((generation as u64) << 32 | index as u64)
    }

    #[inline]
    fn index(self) -> u32 {
        self.0 as u32
    }

    #[inline]
    fn generation(self) -> u32 {
        (self.0 >> 32) as u32
    }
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
#[path = "tests/entity/proptest_tests/mod.rs"]
mod proptest_tests;

#[cfg(test)]
#[path = "tests/entity/mod.rs"]
mod tests;
