use super::*;
use acacia_core::Entity;
use acacia_physics2d::events::JointBreakEvent2D;
use acacia_physics2d::{PhysicsWorld2D, PhysicsWorlds2D, WorldId2D};
use std::sync::Arc;

include!("tests.rs");

mod classification;
mod polygons;
