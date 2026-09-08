//! The engine packages this runtime can mount a document against.
//!
//! A compiled document records every package its elements need: who owns the
//! package, the authoring schema version it was compiled against, and the
//! mounted extension the package's elements run on. A runtime is assembled
//! from plugins, so the set of packages it has is a runtime fact, not a build
//! one. Each package's plugin registers its descriptor here and the canvas
//! mount compares the two: a document that needs something this runtime does
//! not have is refused whole, never mounted with elements nothing implements.

use acacia_core::Resource;
use acacia_ui_api::UiAuthoringFragment;
use acacia_ui_core::{compiled::CompiledPackageRequirement, CompiledUiDocument};

/// One engine package a runtime has registered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiPackageDescriptor {
    /// The package's owner key.
    pub owner: String,
    /// The authoring schema version this runtime's package implements.
    pub schema_version: u32,
    /// The mounted extension this package provides, when it has one.
    pub runtime_extension: Option<String>,
}

impl UiPackageDescriptor {
    /// The descriptor a package's authoring fragment describes.
    pub fn from_fragment(fragment: &UiAuthoringFragment) -> Self {
        Self {
            owner: fragment.owner().as_str().to_owned(),
            schema_version: fragment.schema_version(),
            runtime_extension: fragment
                .runtime_extension()
                .map(|key| key.as_str().to_owned()),
        }
    }
}

/// Why a runtime cannot mount a document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiPackageRefusal {
    /// The runtime has no package with this owner.
    MissingPackage { owner: String },
    /// The runtime's package implements a different authoring schema version.
    SchemaVersion {
        owner: String,
        document: u32,
        runtime: u32,
    },
    /// The runtime's package does not provide the extension the document's
    /// elements need.
    MissingExtension { owner: String, extension: String },
}

impl std::fmt::Display for UiPackageRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingPackage { owner } => {
                write!(f, "the runtime has no `{owner}` package registered")
            }
            Self::SchemaVersion {
                owner,
                document,
                runtime,
            } => write!(
                f,
                "the document was compiled against `{owner}` authoring schema version {document}, \
                 but this runtime implements version {runtime}"
            ),
            Self::MissingExtension { owner, extension } => write!(
                f,
                "the `{owner}` package in this runtime does not provide the `{extension}` \
                 mounted extension"
            ),
        }
    }
}

/// Every engine package registered with this runtime.
#[derive(Debug, Default)]
pub struct UiPackageRegistry {
    packages: Vec<UiPackageDescriptor>,
}

impl Resource for UiPackageRegistry {}

impl UiPackageRegistry {
    /// A runtime with no engine packages.
    pub fn new() -> Self {
        Self::default()
    }

    /// Register `descriptor`, replacing the entry a previous registration of
    /// the same owner left.
    pub fn register(&mut self, descriptor: UiPackageDescriptor) {
        match self
            .packages
            .iter_mut()
            .find(|known| known.owner == descriptor.owner)
        {
            Some(known) => *known = descriptor,
            None => self.packages.push(descriptor),
        }
    }

    /// The package `owner` registered, when it did.
    pub fn get(&self, owner: &str) -> Option<&UiPackageDescriptor> {
        self.packages.iter().find(|known| known.owner == owner)
    }

    /// Every registered package.
    pub fn packages(&self) -> &[UiPackageDescriptor] {
        &self.packages
    }

    /// Why this runtime cannot mount a document that needs `required`, or
    /// `None` when it can.
    pub fn refusal(&self, document: &CompiledUiDocument) -> Option<UiPackageRefusal> {
        document
            .packages()
            .iter()
            .find_map(|package| self.refuse(document, package))
    }

    fn refuse(
        &self,
        document: &CompiledUiDocument,
        package: &CompiledPackageRequirement,
    ) -> Option<UiPackageRefusal> {
        let owner = document.string(package.owner);
        let Some(registered) = self.get(owner) else {
            return Some(UiPackageRefusal::MissingPackage {
                owner: owner.to_owned(),
            });
        };
        if registered.schema_version != package.schema_version {
            return Some(UiPackageRefusal::SchemaVersion {
                owner: owner.to_owned(),
                document: package.schema_version,
                runtime: registered.schema_version,
            });
        }
        match package.runtime_extension.map(|id| document.string(id)) {
            Some(extension) if registered.runtime_extension.as_deref() != Some(extension) => {
                Some(UiPackageRefusal::MissingExtension {
                    owner: owner.to_owned(),
                    extension: extension.to_owned(),
                })
            }
            _ => None,
        }
    }
}

#[cfg(test)]
#[path = "tests/packages/mod.rs"]
mod tests;
