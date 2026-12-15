//! One authored surface an engine crate implements, and who owes it coverage.

use std::fmt;

use acacia_api_desc::{DescriptorId, DescriptorKey};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Stable identity of one authoring entry.
///
/// The identity is the UUIDv5 descriptor id of the entry's fully qualified
/// `owner.kind.name` key, so two crates that describe the same surface
/// necessarily produce the same number and no fragment allocates a
/// process-local ordinal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct UIAuthoringEntryId(Uuid);

impl UIAuthoringEntryId {
    /// The identity of `key`.
    pub fn from_key(key: &DescriptorKey) -> Self {
        Self(key.descriptor_id().value())
    }

    /// The descriptor id behind this identity.
    pub fn descriptor_id(self) -> DescriptorId {
        DescriptorId::from_uuid(self.0)
    }
}

impl fmt::Display for UIAuthoringEntryId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

/// Which authoring surface an entry describes.
///
/// The kind is part of an entry's key, so an element and an attribute may
/// share a name without sharing an identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum UIAuthoringEntryKind {
    /// An authored element tag.
    Element,
    /// An authored attribute name.
    Attribute,
    /// A canonical style longhand.
    Property,
    /// A style shorthand expanded into longhands before the cascade.
    Shorthand,
    /// A keyword spelling some longhand's value grammar accepts.
    Keyword,
    /// A selector construct the style engine matches.
    Selector,
    /// A pseudo-class the style engine matches.
    PseudoClass,
    /// A pseudo-element the style engine gives a style of its own.
    PseudoElement,
}

impl UIAuthoringEntryKind {
    /// The kind's segment in an entry key.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Element => "element",
            Self::Attribute => "attribute",
            Self::Property => "property",
            Self::Shorthand => "shorthand",
            Self::Keyword => "keyword",
            Self::Selector => "selector",
            Self::PseudoClass => "pseudo-class",
            Self::PseudoElement => "pseudo-element",
        }
    }
}

impl fmt::Display for UIAuthoringEntryKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Who owes an entry its coverage, and where that coverage lives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UIAuthoringObligation {
    /// The engine owns this surface; `scenario` names the executable scenario
    /// that must cover it end to end.
    Core { scenario: String },
    /// An optional package owns this surface; `suite` names the package's own
    /// conformance suite, which owns its behavior assertions.
    Package { owner: DescriptorKey, suite: String },
}

impl UIAuthoringObligation {
    /// The coverage owner's name, for diagnostics.
    pub fn coverage(&self) -> &str {
        match self {
            Self::Core { scenario } => scenario,
            Self::Package { suite, .. } => suite,
        }
    }
}

/// One authored surface: its identity, what it is, and who covers it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UIAuthoringEntry {
    key: DescriptorKey,
    id: UIAuthoringEntryId,
    kind: UIAuthoringEntryKind,
    name: String,
    obligation: UIAuthoringObligation,
}

impl UIAuthoringEntry {
    /// Describe one surface owned by `owner`.
    ///
    /// The key is `owner.kind.name`; the identity follows from it.
    pub fn new(
        owner: &DescriptorKey,
        kind: UIAuthoringEntryKind,
        name: impl Into<String>,
        obligation: UIAuthoringObligation,
    ) -> Result<Self, acacia_api_desc::DescriptorError> {
        let name = name.into();
        let key = DescriptorKey::new(format!("{}.{}.{name}", owner.as_str(), kind.as_str()))?;
        let id = UIAuthoringEntryId::from_key(&key);
        Ok(Self {
            key,
            id,
            kind,
            name,
            obligation,
        })
    }

    /// This entry's fully qualified key.
    pub fn key(&self) -> &DescriptorKey {
        &self.key
    }

    /// This entry's stable identity.
    pub fn id(&self) -> UIAuthoringEntryId {
        self.id
    }

    /// Which surface this entry describes.
    pub fn kind(&self) -> UIAuthoringEntryKind {
        self.kind
    }

    /// The authored name: a tag, an attribute, an action, or a style name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Who owes this entry its coverage.
    pub fn obligation(&self) -> &UIAuthoringObligation {
        &self.obligation
    }
}
