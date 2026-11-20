use shared::Processor;

#[path = "fixture_shared.rs"]
mod shared;
pub use shared::*;
#[path = "fixture_spatial.rs"]
mod spatial;
pub use spatial::*;

pub fn instance_bytes() -> usize {
    size_of::<Processor>()
}
