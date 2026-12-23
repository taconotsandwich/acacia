use crate::NODE_FILE_FORMAT as NODE_FORMAT;

include!("setup.rs");
include!("ownership.rs");

mod preparation;
#[cfg(feature = "dimension-3d")]
mod registered_load;
mod reparent;
mod scene_readiness;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
mod splines;
mod unload;
