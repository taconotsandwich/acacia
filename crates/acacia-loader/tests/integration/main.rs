//! The crate's one integration test binary.

#[cfg(feature = "authoring")]
mod dlc;
#[cfg(feature = "std")]
mod eviction_contract;
#[cfg(feature = "authoring")]
mod loader;
