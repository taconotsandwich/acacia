use crate::NODE_FILE_FORMAT as NODE_FORMAT;
#[cfg(feature = "dimension-3d")]
use acacia_core::Vector3;
#[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_core::engine::ToScript;

include!("validation.rs");
include!("load_behavior.rs");
include!("dimensions.rs");
include!("composition.rs");
include!("groups.rs");
