pub mod dispatch;
pub use dispatch::{
    dispatch_collision_events_2d, dispatch_collision_events_3d, dispatch_trigger_events_2d,
    dispatch_trigger_events_3d,
};

#[cfg(test)]
#[path = "../tests/ffi/collision_events/mod.rs"]
mod tests;
