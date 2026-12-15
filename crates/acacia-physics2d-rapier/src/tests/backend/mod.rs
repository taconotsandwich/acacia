use std::sync::Arc;

use acacia_core::{Entity, PhysicsEventPhase};
use acacia_physics2d::backend::{PhysicsBackend2D, PhysicsLiveEntities2D};
use acacia_physics2d::components::Rigidbody2D;
use acacia_physics2d::events::JointBrokenEvent2D;
use acacia_physics2d::queries::QueryShape2D;
use acacia_physics2d::{PhysicsWorld2D, PhysicsWorlds2D, WorldId2D};
use smallvec::SmallVec;

use super::*;

include!("tests.rs");

mod classification;
mod core;
mod polygons;
