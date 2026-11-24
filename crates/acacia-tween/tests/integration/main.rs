//! The crate's one integration test binary.

mod ease_tests;
#[cfg(all(feature = "ffi", feature = "dimension-3d"))]
mod ffi;
#[path = "../support/outcomes.rs"]
mod outcomes;
mod pool_tests;
#[cfg(all(feature = "dimension-3d", feature = "profiler"))]
mod profiler_tests;
#[cfg(feature = "dimension-3d")]
mod property_tests;
#[cfg(feature = "dimension-3d")]
mod snapshot_tests;
#[cfg(feature = "dimension-3d")]
mod system_tests;
