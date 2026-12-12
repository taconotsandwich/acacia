include!("setup.rs");
include!("ownership.rs");

mod preparation;
#[cfg(feature = "dimension-3d")]
mod registered_load;
mod reparent;
mod scene_readiness;
mod unload;
