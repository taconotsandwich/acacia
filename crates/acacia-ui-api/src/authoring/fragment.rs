//! One crate's immutable contribution to the authoring inventory.

use acacia_api_desc::{DescriptorError, DescriptorKey};

use crate::authoring::entry::{UiAuthoringEntry, UiAuthoringEntryKind, UiAuthoringObligation};

/// Everything one crate declares about the surfaces it implements.
///
/// A fragment is immutable data: the owning crate builds it from its own
/// tables, and the merger validates it against every other fragment. Nothing
/// merges fragments except [`crate::authoring::merge_authoring_fragments`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiAuthoringFragment {
    owner: DescriptorKey,
    schema_version: u32,
    runtime_extension: Option<DescriptorKey>,
    entries: Vec<UiAuthoringEntry>,
}

impl UiAuthoringFragment {
    /// Start a fragment owned by `owner` at `schema_version`.
    pub fn new(owner: DescriptorKey, schema_version: u32) -> Self {
        Self {
            owner,
            schema_version,
            runtime_extension: None,
            entries: Vec::new(),
        }
    }

    /// Name the mounted extension key a runtime must register before a
    /// document that uses this fragment's elements can mount.
    pub fn with_runtime_extension(mut self, key: DescriptorKey) -> Self {
        self.runtime_extension = Some(key);
        self
    }

    /// Add one entry owned by this fragment.
    pub fn entry(
        mut self,
        kind: UiAuthoringEntryKind,
        name: impl Into<String>,
        obligation: UiAuthoringObligation,
    ) -> Result<Self, DescriptorError> {
        let entry = UiAuthoringEntry::new(&self.owner, kind, name, obligation)?;
        self.entries.push(entry);
        Ok(self)
    }

    /// Add one engine-owned entry covered by `scenario`.
    pub fn core_entry(
        self,
        kind: UiAuthoringEntryKind,
        name: impl Into<String>,
        scenario: &str,
    ) -> Result<Self, DescriptorError> {
        self.entry(
            kind,
            name,
            UiAuthoringObligation::Core {
                scenario: scenario.to_owned(),
            },
        )
    }

    /// Add one package-owned entry whose behavior belongs to `suite`.
    pub fn package_entry(
        self,
        kind: UiAuthoringEntryKind,
        name: impl Into<String>,
        suite: &str,
    ) -> Result<Self, DescriptorError> {
        let owner = self.owner.clone();
        self.entry(
            kind,
            name,
            UiAuthoringObligation::Package {
                owner,
                suite: suite.to_owned(),
            },
        )
    }

    /// The crate or package that owns every entry here.
    pub fn owner(&self) -> &DescriptorKey {
        &self.owner
    }

    /// The version of this owner's authoring schema.
    pub fn schema_version(&self) -> u32 {
        self.schema_version
    }

    /// The mounted extension key this fragment's elements require, when it
    /// contributes package elements.
    pub fn runtime_extension(&self) -> Option<&DescriptorKey> {
        self.runtime_extension.as_ref()
    }

    /// The entries this fragment contributes, in declaration order.
    pub fn entries(&self) -> &[UiAuthoringEntry] {
        &self.entries
    }
}
