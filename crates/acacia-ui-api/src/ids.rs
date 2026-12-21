//! Stable identities shared by every UI language surface.
//!
//! Each identifier fixes one explicit integer width. Identifiers are opaque
//! numbers: no surface derives meaning from their ordering, and none of them
//! carries a pointer or a platform-sized integer.

use acacia_api_desc::DescriptorKey;

const KEYWORD_KEY_PREFIX: &str = "acacia-ui-style.keyword.";

ui_id! {
    /// Stable identifier of one canonical style longhand or control state property.
    pub struct UIPropertyId(u32);
}

ui_id! {
    /// Stable identifier of one property-specific style keyword.
    pub struct UIKeywordId(u32);
}

ui_id! {
    /// Stable identifier of one authored semantic action name.
    pub struct UIActionId(u32);
}

ui_id! {
    /// Stable identifier of one interned custom presentation state.
    pub struct UIStateId(u32);
}

ui_id! {
    /// Stable identifier of one compiled binding slot.
    pub struct UIBindingId(u32);
}

ui_id! {
    /// Stable identifier of one authored collection.
    pub struct UICollectionId(u32);
}

ui_id! {
    /// Stable identifier of one field within a collection record.
    pub struct UICollectionFieldId(u32);
}

ui_id! {
    /// Identifier of one mounted document instance.
    pub struct UIDocumentInstanceId(u64);
}

ui_id! {
    /// Identifier of one physical or logical pointer.
    pub struct UIPointerId(u64);
}

/// Identity of one listener slot on its element, minted by the engine. A
/// process never mints the same value twice, and zero names no listener.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct UIListenerId(u64);

impl UIListenerId {
    #[cfg(test)]
    pub(crate) const NONE: Self = Self(0);

    pub(crate) const fn new(value: u64) -> Self {
        Self(value)
    }

    /// Raw generational identifier value.
    pub const fn value(self) -> u64 {
        self.0
    }

    #[cfg(test)]
    pub(crate) const fn is_none(self) -> bool {
        self.0 == 0
    }
}

impl UIActionId {
    /// Derive the identifier of an authored action name.
    pub const fn from_name(name: &str) -> Self {
        Self::new(derived_id(name))
    }
}

impl UIBindingId {
    /// Derive the identifier of an authored binding name.
    pub const fn from_name(name: &str) -> Self {
        Self::new(derived_id(name))
    }
}

impl UICollectionId {
    /// Derive the identifier of an authored collection name.
    pub const fn from_name(name: &str) -> Self {
        Self::new(derived_id(name))
    }
}

impl UICollectionFieldId {
    /// Derive the identifier of a record field name.
    pub const fn from_name(name: &str) -> Self {
        Self::new(derived_id(name))
    }
}

/// 32-bit FNV-1a hash of the authored name's UTF-8 bytes, reserving zero for
/// the empty name.
pub(crate) const fn derived_id(name: &str) -> u32 {
    if name.is_empty() {
        return 0;
    }

    match acacia_core::fnv1a32(name.as_bytes()) {
        0 => 1,
        hash => hash,
    }
}

impl UIKeywordId {
    /// Derive the identifier of a style keyword spelling.
    pub fn from_spelling(spelling: &str) -> Self {
        if spelling.is_empty() {
            return Self::NONE;
        }
        let key = format!("{KEYWORD_KEY_PREFIX}{spelling}");
        let Ok(key) = DescriptorKey::new(key) else {
            return Self::NONE;
        };
        match key.descriptor_id().value().as_fields().0 {
            0 => Self::new(1),
            derived => Self::new(derived),
        }
    }
}

#[cfg(test)]
#[path = "tests/ids/mod.rs"]
mod tests;
