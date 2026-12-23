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

#[cfg(feature = "authoring")]
pub use component::{ComponentCategory, ComponentClassification};
pub use component::{
    ComponentDescriptor, ComponentDimension, DEFAULT_COMPONENT_DESCRIPTOR_KEYS, RoleScope,
    default_descriptor_key_for_component, default_descriptor_ref_for_component, is_absolute_http_url,
    project_asset_path_error,
};
pub use editor_icons::EditorIcons;
#[cfg(feature = "authoring")]
pub use field::{DescriptorValue, FieldAttribute};
pub use field::{FieldDescriptor, FieldType, FieldVisibility, ReferenceContract, ReferenceImplementer};
pub use identity::{DescriptorError, DescriptorId, DescriptorKey, DescriptorRef, FieldId};
pub use type_name::is_canonical_type_name;

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;
