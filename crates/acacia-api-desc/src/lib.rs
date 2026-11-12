#![forbid(unsafe_code)]
#![cfg_attr(not(feature = "std"), no_std)]
#![warn(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    clippy::alloc_instead_of_core
)]

//! Canonical machine-readable API and component descriptors.
//!
//! This crate is the shared descriptor spine for Rust runtime components,
//! generated C# script descriptors, node-file serialization, editor
//! inspectors, and binding generation. ECS storage IDs remain transient;
//! descriptor IDs are stable UUIDv5 values derived from canonical keys.
//!
//! Only the descriptor *data model* lives here, because the shipped runtime
//! links this crate to resolve stable descriptor and field ids while decoding
//! node files. The manifest wire layer (assembly, versioning, whole-set
//! validation) is editor/tooling-only and lives in `acacia-api-manifest`.

extern crate alloc;

#[cfg(all(test, not(feature = "std")))]
extern crate std;

mod component;
mod editor_icons;
mod field;
mod identity;
mod type_name;

pub use component::*;
pub use editor_icons::EditorIcons;
pub use field::*;
pub use identity::*;
pub use type_name::is_canonical_type_name;

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;
