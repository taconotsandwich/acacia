#[path = "fixture_shared.rs"]
mod shared;
pub use shared::{Counters, descriptor, factory, parameters, spatial_descriptor};
#[cfg(feature = "dimension-3d")]
#[path = "fixture_spatial.rs"]
mod spatial;
#[cfg(feature = "dimension-3d")]
pub use spatial::spatial_factory;
