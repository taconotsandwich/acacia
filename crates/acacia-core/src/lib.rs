#![cfg_attr(not(feature = "std"), no_std)]
#![warn(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    clippy::alloc_instead_of_core
)]

extern crate alloc;

#[cfg(all(test, not(feature = "std")))]
extern crate std;

#[doc(hidden)]
pub mod __private;
pub mod asset_id;
mod asset_resolution;
pub mod color;
pub mod cursor;
pub mod dependency_graph;
pub mod entity;
pub mod playback;

pub use acacia_reflect::component;
pub use acacia_reflect::{
    CloneFn, ComponentInfo, ComponentRegistry, ComponentTypeId, DropFn, RemovalPolicy, RequiredComponent,
    RequiredDefaultFn, TypedComponentTypeId,
};
pub use asset_id::{Asset, AssetId, AssetIdParseError, AssetRef, AssetTypeId, Resource};
pub use asset_resolution::{AssetReferenceResolution, resolve_asset_reference};
pub use color::{Color, Color32};
pub use cursor::CursorLockMode;
pub use dependency_graph::{DependencyGraph, DependencyGraphError};
pub use entity::{ArchetypeId, Entity, EntityId, EntityMeta};

pub use __private::set_fresh_id_seed;

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;
