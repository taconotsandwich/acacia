//! Stable identities shared by every UI language surface.
//!
//! Each identifier fixes one explicit integer width. Identifiers are opaque
//! numbers: no surface derives meaning from their ordering, and none of them
//! carries a pointer or a platform-sized integer.

use acacia_api_desc::DescriptorKey;

/// The authoring key every style keyword is filed under.
///
/// A keyword belongs to the style engine's authoring surface, so it is named
/// the way every other entry there is named and derives its identity from the
/// same key. Keeping the prefix here rather than in the style crate is what
/// lets a keyword identifier be computed without a running engine.
const KEYWORD_KEY_PREFIX: &str = "acacia-ui-style.keyword.";

crate::abi_id! {
    /// Stable identifier of one canonical style longhand.
    pub struct UiPropertyId(u32);
}

crate::abi_id! {
    /// Stable identifier of one property-specific style keyword.
    pub struct UiKeywordId(u32);
}

crate::abi_id! {
    /// Stable identifier of one authored semantic action name.
    pub struct UiActionId(u32);
}

crate::abi_id! {
    /// Stable identifier of one interned custom presentation state.
    pub struct UiStateId(u32);
}

crate::abi_id! {
    /// Stable identifier of one compiled binding slot.
    pub struct UiBindingId(u32);
}

crate::abi_id! {
    /// Stable identifier of one authored collection.
    pub struct UiCollectionId(u32);
}

crate::abi_id! {
    /// Stable identifier of one field within a collection record.
    pub struct UiCollectionFieldId(u32);
}

crate::abi_id! {
    /// Identifier of one mounted document instance.
    pub struct UiDocumentInstanceId(u64);
}

crate::abi_id! {
    /// Identifier of one physical or logical pointer.
    pub struct UiPointerId(u64);
}

crate::abi_id! {
    /// Identifier of one queued presentation command.
    pub struct UiCommandId(u64);
}

/// Identity of one listener within its host, minted by the engine from a
/// generational handle table.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct UiListenerId(u64);

impl UiListenerId {
    #[cfg(test)]
    pub(crate) const ZERO: Self = Self(0);

    #[cfg(test)]
    pub(crate) const fn new(value: u64) -> Self {
        Self(value)
    }

    /// Raw generational identifier value.
    pub const fn value(self) -> u64 {
        self.0
    }

    #[cfg(test)]
    pub(crate) const fn is_zero(self) -> bool {
        self.0 == 0
    }
}

impl crate::abi::AbiType for UiListenerId {
    const ABI_NAME: &'static str = "UiListenerId";
    const ABI_SIZE: u32 = <u64 as crate::abi::AbiType>::ABI_SIZE;
    const ABI_ALIGN: u32 = <u64 as crate::abi::AbiType>::ABI_ALIGN;

    fn abi_write(&self, out: &mut [u8]) {
        crate::abi::AbiType::abi_write(&self.0, out);
    }

    fn abi_read(input: &[u8]) -> Result<Self, crate::abi::AbiDecodeError> {
        Ok(Self(<u64 as crate::abi::AbiType>::abi_read(input)?))
    }
}

impl crate::abi::AbiId for UiListenerId {
    const ABI_REPR: &'static str = <u64 as crate::abi::AbiType>::ABI_NAME;
}

crate::abi_id! {
    /// Position in the retained semantic action stream.
    pub struct UiActionCursor(u64);
}

impl UiActionId {
    /// Derive the identifier of an authored action name.
    ///
    /// Zero is reserved for "no action", so an empty name never collides with
    /// a real one.
    pub const fn from_name(name: &str) -> Self {
        Self::new(derived_id(name))
    }
}

impl UiBindingId {
    /// Derive the identifier of an authored binding name.
    ///
    /// The name is the slot. A consumer that knows the name a document was
    /// authored with reaches the slot the compiler recorded, and zero is
    /// reserved for "no binding".
    pub const fn from_name(name: &str) -> Self {
        Self::new(derived_id(name))
    }
}

impl UiCollectionId {
    /// Derive the identifier of an authored collection name.
    ///
    /// `acacia-items` names a collection the same way `acacia-bind-text` names a
    /// binding: the name is the identity, so a caller that knows what the
    /// document was authored with reaches the collection without asking a
    /// running engine what number it was given. Zero is reserved for "no
    /// collection".
    pub const fn from_name(name: &str) -> Self {
        Self::new(derived_id(name))
    }
}

impl UiCollectionFieldId {
    /// Derive the identifier of a record field name.
    ///
    /// A template reads `$item.<field>`; a record carries its fields under the
    /// same names. Both sides compute this number from the name, so a record
    /// written by a caller that never saw the compiled document still lands in
    /// the fields the template reads. Zero is reserved for "no field".
    pub const fn from_name(name: &str) -> Self {
        Self::new(derived_id(name))
    }
}

/// The identifier an authored name derives.
///
/// This is the 32-bit FNV-1a hash of the name's UTF-8 bytes, with zero
/// reserved for the empty name. Every language surface computes the same
/// number from the same name without consulting a running engine, so one
/// statement of the hash stands for all of them.
pub(crate) const fn derived_id(name: &str) -> u32 {
    if name.is_empty() {
        return 0;
    }

    match acacia_core::fnv1a32(name.as_bytes()) {
        0 => 1,
        hash => hash,
    }
}

impl UiKeywordId {
    /// Derive the identifier of a style keyword spelling.
    ///
    /// The identity is the first 32 bits of the UUID the authoring manifest
    /// files the same keyword under, so one derivation rule serves both
    /// surfaces and no second table can disagree with the first. A spelling
    /// carries one identifier everywhere: `none` is the same number for every
    /// property that accepts it, and a property says which of them it takes by
    /// publishing its own keyword list rather than by owning a private
    /// numbering.
    ///
    /// Zero is reserved for "no keyword", so a spelling that is not a
    /// descriptor key -- empty, non-ASCII, padded, or holding a control
    /// character -- answers zero instead of colliding with a real one.
    pub fn from_spelling(spelling: &str) -> Self {
        if spelling.is_empty() {
            return Self::ZERO;
        }
        let key = format!("{KEYWORD_KEY_PREFIX}{spelling}");
        let Ok(key) = DescriptorKey::new(key) else {
            return Self::ZERO;
        };
        match key.descriptor_id().value().as_fields().0 {
            0 => Self::new(1),
            derived => Self::new(derived),
        }
    }
}

crate::abi_record! {
    /// Identity of one mounted element.
    ///
    /// `slot` indexes the mounted identity table whose internal key is the
    /// full collision-free authored tuple: document instance, component
    /// instance path, and authored identifier. `generation` distinguishes
    /// successive occupants of the same slot, so a stale handle is rejected
    /// instead of addressing an unrelated element.
    pub struct UiElementId {
        /// Index into the mounted identity table.
        pub slot: u64,
        /// Mount generation of the occupant this identity refers to.
        pub generation: u32,
        /// Reserved; always zero.
        pub reserved: crate::abi::UiReserved32,
    }
}

impl UiElementId {
    /// The identity no mounted element ever has.
    pub const NONE: Self = Self {
        slot: 0,
        generation: 0,
        reserved: crate::abi::UiReserved32::ZERO,
    };

    /// Identity of the occupant of `slot` at `generation`.
    pub const fn new(slot: u64, generation: u32) -> Self {
        Self {
            slot,
            generation,
            reserved: crate::abi::UiReserved32::ZERO,
        }
    }

    /// Whether this is the reserved empty identity.
    pub const fn is_none(self) -> bool {
        self.slot == 0 && self.generation == 0
    }
}

#[cfg(test)]
#[path = "tests/ids/mod.rs"]
mod tests;
