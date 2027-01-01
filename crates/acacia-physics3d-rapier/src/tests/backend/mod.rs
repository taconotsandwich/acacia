use acacia_core::Quaternion;
use acacia_physics_rapier::dim3::vec3_from_rapier;
use acacia_physics3d::PhysicsBackend3D;

use super::*;

include!("core.rs");
include!("events.rs");
include!("queries.rs");
include!("bodies.rs");

mod classification;
