#![cfg_attr(not(feature = "std"), no_std)]
#![forbid(unsafe_code)]
#![warn(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    clippy::alloc_instead_of_core
)]

extern crate alloc;

#[cfg(all(test, not(feature = "std")))]
extern crate std;

mod collections {
    #[cfg(not(feature = "std"))]
    pub(crate) use hashbrown::HashMap;
    #[cfg(feature = "std")]
    pub(crate) use std::collections::HashMap;
}

pub mod component;

pub use component::{
    CloneFn, ComponentInfo, ComponentRegistry, ComponentTypeId, DropFn, EnableableComponent,
    RemovalPolicy, RequiredComponent, RequiredDefaultFn, TypedComponentTypeId,
};
