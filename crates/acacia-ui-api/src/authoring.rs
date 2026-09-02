//! The authoring inventory: what an author may write, and who implements it.
//!
//! Every crate that implements an authored surface publishes one immutable
//! [`UiAuthoringFragment`] describing exactly what it owns. The compiler picks
//! the fragments a build selects and calls [`merge_authoring_fragments`], the
//! only merge in the engine, which validates and orders them into a
//! [`UiAuthoringManifest`]. Nothing else defines the same entries: there is no
//! runtime registry of tags, no editor copy of the property list, and no
//! second inventory a package can drift from.

mod entry;
mod fragment;
mod manifest;

pub use entry::{
    UiAuthoringEntry, UiAuthoringEntryId, UiAuthoringEntryKind, UiAuthoringObligation,
};
pub use fragment::UiAuthoringFragment;
pub use manifest::{
    merge_authoring_fragments, UiAuthoringDigest, UiAuthoringManifest, UiAuthoringMergeError,
    UiAuthoringPackage,
};

#[cfg(test)]
#[path = "tests/authoring/mod.rs"]
mod tests;
