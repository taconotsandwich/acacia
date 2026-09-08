//! The one deterministic merge of authoring fragments into a checked manifest.

use std::collections::BTreeMap;
use std::fmt;

use acacia_api_desc::DescriptorKey;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::authoring::entry::{
    UiAuthoringEntry, UiAuthoringEntryId, UiAuthoringEntryKind, UiAuthoringObligation,
};
use crate::authoring::fragment::UiAuthoringFragment;

/// Namespace of the composite manifest digest.
const DIGEST_URI_PREFIX: &str = "acacia://ui-authoring-manifest/";

/// Why a set of fragments does not form a manifest.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum UiAuthoringMergeError {
    #[error("authoring entry '{key}' is declared twice")]
    DuplicateKey { key: DescriptorKey },
    #[error("authoring entries '{first}' and '{second}' share identity {id}")]
    IdCollision {
        first: DescriptorKey,
        second: DescriptorKey,
        id: UiAuthoringEntryId,
    },
    #[error("authoring entry '{key}' is not owned by its fragment '{owner}'")]
    OwnerMismatch {
        key: DescriptorKey,
        owner: DescriptorKey,
    },
    #[error("owner '{owner}' declares schema versions {first} and {second}")]
    SchemaVersionConflict {
        owner: DescriptorKey,
        first: u32,
        second: u32,
    },
    #[error("authoring entry '{key}' names no coverage owner")]
    MissingCoverageOwner { key: DescriptorKey },
    #[error("'{first}' and '{second}' both declare the {kind} '{name}'")]
    DuplicateSurface {
        first: DescriptorKey,
        second: DescriptorKey,
        kind: UiAuthoringEntryKind,
        name: String,
    },
}

/// One owner's presence in a merged manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiAuthoringPackage {
    owner: DescriptorKey,
    schema_version: u32,
    runtime_extension: Option<DescriptorKey>,
}

impl UiAuthoringPackage {
    /// The crate or package this record describes.
    pub fn owner(&self) -> &DescriptorKey {
        &self.owner
    }

    /// The version of this owner's authoring schema.
    pub fn schema_version(&self) -> u32 {
        self.schema_version
    }

    /// The mounted extension a runtime must register for this owner's
    /// elements, when it contributes any.
    pub fn runtime_extension(&self) -> Option<&DescriptorKey> {
        self.runtime_extension.as_ref()
    }
}

/// A digest over every entry and owner a manifest contains.
///
/// A compiled document stores the digest of the manifest it was compiled
/// against, so a runtime assembled from a different set of packages is
/// rejected instead of mounting against a surface it does not implement.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct UiAuthoringDigest(Uuid);

impl UiAuthoringDigest {
    /// The digest of `text`, the manifest's canonical description.
    fn of(text: &str) -> Self {
        let name = format!("{DIGEST_URI_PREFIX}{text}");
        Self(Uuid::new_v5(&Uuid::NAMESPACE_URL, name.as_bytes()))
    }

    /// The digest as a UUID.
    pub fn uuid(self) -> Uuid {
        self.0
    }
}

impl fmt::Display for UiAuthoringDigest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0.simple(), f)
    }
}

/// The assembled authoring inventory: every surface the selected engine and
/// package fragments implement, ordered by identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiAuthoringManifest {
    entries: Vec<UiAuthoringEntry>,
    packages: Vec<UiAuthoringPackage>,
    digest: UiAuthoringDigest,
}

impl UiAuthoringManifest {
    /// Every entry, ordered by identity.
    pub fn entries(&self) -> &[UiAuthoringEntry] {
        &self.entries
    }

    /// Every owner that contributed, ordered by key.
    pub fn packages(&self) -> &[UiAuthoringPackage] {
        &self.packages
    }

    /// The digest of this assembly.
    pub fn digest(&self) -> UiAuthoringDigest {
        self.digest
    }

    /// The entry declaring `name` as `kind`, when the assembly has one.
    ///
    /// One assembly declares a name once per kind, so this answer is exact:
    /// two owners that both claim the same element do not merge.
    pub fn entry(&self, kind: UiAuthoringEntryKind, name: &str) -> Option<&UiAuthoringEntry> {
        self.entries
            .iter()
            .find(|entry| entry.kind() == kind && entry.name() == name)
    }

    /// The owner record for `owner`, when it contributed.
    pub fn package(&self, owner: &DescriptorKey) -> Option<&UiAuthoringPackage> {
        self.packages
            .iter()
            .find(|package| package.owner() == owner)
    }

    /// One line per entry and owner, in manifest order.
    ///
    /// This is what the digest is taken over and what a checked snapshot
    /// compares, so any change to identity, ownership, coverage, or schema
    /// version shows up as a changed line.
    pub fn describe(&self) -> String {
        let mut text = String::new();
        for package in &self.packages {
            let extension = package
                .runtime_extension()
                .map(DescriptorKey::as_str)
                .unwrap_or("-");
            text.push_str(&format!(
                "owner {} schema={} extension={extension}\n",
                package.owner(),
                package.schema_version()
            ));
        }
        for entry in &self.entries {
            text.push_str(&format!(
                "entry {} {} {} {} coverage={}\n",
                entry.id(),
                entry.kind(),
                entry.name(),
                entry.key(),
                entry.obligation().coverage()
            ));
        }
        text
    }
}

/// Merge `fragments` into one manifest, or say why they do not form one.
///
/// This is the only assembly of authoring fragments in the engine. It is
/// order-independent: entries come out sorted by identity and owners by key,
/// so the same selection of packages always produces the same manifest and
/// the same digest.
pub fn merge_authoring_fragments(
    fragments: &[UiAuthoringFragment],
) -> Result<UiAuthoringManifest, UiAuthoringMergeError> {
    let mut packages: BTreeMap<DescriptorKey, UiAuthoringPackage> = BTreeMap::new();
    for fragment in fragments {
        let record = UiAuthoringPackage {
            owner: fragment.owner().clone(),
            schema_version: fragment.schema_version(),
            runtime_extension: fragment.runtime_extension().cloned(),
        };
        match packages.get(fragment.owner()) {
            Some(existing) if existing.schema_version != record.schema_version => {
                return Err(UiAuthoringMergeError::SchemaVersionConflict {
                    owner: record.owner,
                    first: existing.schema_version,
                    second: record.schema_version,
                });
            }
            _ => {
                packages.insert(record.owner.clone(), record);
            }
        }
    }

    let mut by_id: BTreeMap<UiAuthoringEntryId, UiAuthoringEntry> = BTreeMap::new();
    for fragment in fragments {
        for entry in fragment.entries() {
            validate_entry(entry, fragment.owner())?;
            match by_id.get(&entry.id()) {
                Some(existing) if existing.key() == entry.key() => {
                    return Err(UiAuthoringMergeError::DuplicateKey {
                        key: entry.key().clone(),
                    });
                }
                Some(existing) => {
                    return Err(UiAuthoringMergeError::IdCollision {
                        first: existing.key().clone(),
                        second: entry.key().clone(),
                        id: entry.id(),
                    });
                }
                None => {
                    by_id.insert(entry.id(), entry.clone());
                }
            }
        }
    }

    for (index, entry) in by_id.values().enumerate() {
        if let Some(other) = by_id
            .values()
            .skip(index + 1)
            .find(|other| other.kind() == entry.kind() && other.name() == entry.name())
        {
            return Err(UiAuthoringMergeError::DuplicateSurface {
                first: entry.key().clone(),
                second: other.key().clone(),
                kind: entry.kind(),
                name: entry.name().to_owned(),
            });
        }
    }

    let mut manifest = UiAuthoringManifest {
        entries: by_id.into_values().collect(),
        packages: packages.into_values().collect(),
        digest: UiAuthoringDigest(Uuid::nil()),
    };
    manifest.digest = UiAuthoringDigest::of(&manifest.describe());
    Ok(manifest)
}

/// An entry belongs to its fragment's owner and names a coverage owner.
fn validate_entry(
    entry: &UiAuthoringEntry,
    owner: &DescriptorKey,
) -> Result<(), UiAuthoringMergeError> {
    let expected = format!("{}.{}.{}", owner.as_str(), entry.kind(), entry.name());
    let owned = entry.key().as_str() == expected
        && match entry.obligation() {
            UiAuthoringObligation::Core { .. } => true,
            UiAuthoringObligation::Package {
                owner: coverage_owner,
                ..
            } => coverage_owner == owner,
        };
    if !owned {
        return Err(UiAuthoringMergeError::OwnerMismatch {
            key: entry.key().clone(),
            owner: owner.clone(),
        });
    }
    if entry.obligation().coverage().trim().is_empty() {
        return Err(UiAuthoringMergeError::MissingCoverageOwner {
            key: entry.key().clone(),
        });
    }
    Ok(())
}
