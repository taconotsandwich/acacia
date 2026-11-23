use shared::Processor;

#[path = "fixture_shared.rs"]
mod shared;
pub use shared::{Counters, descriptor, factory, parameters, spatial_descriptor};
#[path = "fixture_spatial.rs"]
mod spatial;
pub use spatial::spatial_factory;

pub fn instance_bytes() -> usize {
    size_of::<Processor>()
}
