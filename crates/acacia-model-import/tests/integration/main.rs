//! The crate's one integration test binary.

#[cfg(all(feature = "mesh", feature = "animation"))]
mod emit;
#[cfg(all(feature = "mesh", not(feature = "animation")))]
mod static_emit;
