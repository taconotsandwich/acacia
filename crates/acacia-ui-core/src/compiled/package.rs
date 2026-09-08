//! What a compiled document needs from optional engine packages.

use acacia_ui_api::UiAuthoringEntryId;
use serde::{Deserialize, Serialize};

use crate::compiled::node::CompiledNodeId;
use crate::compiled::strings::CompiledStringId;

/// One package a document cannot mount without.
///
/// A document that uses a package element records the package's owner, the
/// authoring schema version it was compiled against, and the extension a
/// runtime must have registered. A runtime assembled without that package
/// rejects the document instead of mounting an element nothing implements.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompiledPackageRequirement {
    /// The package's owner key.
    pub owner: CompiledStringId,
    /// The authoring schema version the document was compiled against.
    pub schema_version: u32,
    /// The mounted extension the package's elements need, when it names one.
    pub runtime_extension: Option<CompiledStringId>,
}

/// One element a package owns.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompiledPackageElement {
    /// The element in the compiled node table.
    pub element: CompiledNodeId,
    /// The authoring entry that declares the element.
    pub entry: UiAuthoringEntryId,
    /// The package requirement that owns it, as an index into the document's
    /// package table.
    pub package: u32,
}
