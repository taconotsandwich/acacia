//! The CPU particle simulation step and its ECS systems.
//!
//! [`simulate_emitter`] is the dimension-generic core: for one `Playing`,
//! CPU-backed emitter it sizes the buffer, advances time, spawns, ages, runs
//! modifiers, integrates motion, and kills expired particles — in the canonical
//! order taken from the GPU `cs_main` compute kernel (particle spec §10):
//!
//! ```text
//! age += dt;
//! <modifiers in author order>
//! pos += vel * dt;
//! ```
//!
//! with spawn happening before the age/modifier/integrate pass (so new
//! particles start at `age = 0`) and kill happening after it.
//!
//! Two thin ECS systems — [`particle_simulate_3d`] and [`particle_simulate_2d`]
//! — resolve each emitter's [`ParticleEffect`] through the [`AssetServer`],
//! read its world transform, and forward to the per-emitter `simulate_step`
//! method (which owns the private runtime fields). 3D and 2D emitters live in
//! disjoint archetypes, so the two systems never alias.
//!
//! ## On `Assets<ParticleEffect>`
//!
//! The engine has no generic `Assets<T>` resource; runtime asset data is reached
//! through [`AssetServer`] + [`Handle<T>`]. These systems therefore take
//! `Res<AssetServer>`, look up the emitter's effect id via `get_handle` /
//! `load`, and read the loaded [`ParticleEffect`] from the handle. Emitters
//! whose effect is not yet loaded are skipped this frame.

use std::sync::Arc;

use acacia_app::Time;
use acacia_core::AssetId;
#[cfg(feature = "particles2d")]
use acacia_core::Entity;
#[cfg(feature = "particles2d")]
use acacia_ecs::GlobalTransform2D;
#[cfg(feature = "particles3d")]
use acacia_ecs::GlobalTransform3D;
use acacia_ecs::{Active, EventWriter, Query, Res, ResMut};
use acacia_loader::{AssetServer, HandleState};
#[cfg(all(feature = "particles2d", feature = "physics-2d"))]
use acacia_physics2d::{
    PhysicsQuery2D, PhysicsWorld2D, PhysicsWorlds2D, QueryTriggerMode2D, WorldId2D,
};
#[cfg(all(feature = "particles3d", feature = "physics-3d"))]
use acacia_physics3d::queries::{PhysicsQueryFilter3D, QueryTriggerMode3D};
#[cfg(all(feature = "particles3d", feature = "physics-3d"))]
use acacia_physics3d::PhysicsWorld3D;
#[cfg(feature = "particles2d")]
use acacia_render2d::{
    select_active_camera2d, viewport_rect, Camera2D, PixelsPerUnit, Rect2, ScreenSize,
};
#[cfg(feature = "particles3d")]
use acacia_render3d::{Camera3D, Frustum};
use glam::Vec2;
// The 2D provider implements the dimension-neutral CollisionProvider trait, so
// it names Vec3 in its own signature without particles3d being enabled.
#[cfg(any(
    feature = "particles3d",
    all(feature = "particles2d", feature = "physics-2d")
))]
use glam::Vec3;

use crate::budget::{should_simulate_while_culled, VfxBudget};
use crate::buffer::{ParticleBuffer, ParticleVec};
use crate::curve::Lerp;
use crate::effect::{ParticleEffect, RenderMode};
#[cfg(feature = "particles2d")]
use crate::emitter::ParticleSystem2D;
#[cfg(feature = "particles3d")]
use crate::emitter::ParticleSystem3D;
use crate::emitter::{EmitterState, ParticleBackend};
use crate::events::{
    CollisionConfig, CollisionProvider, ParticleCollisionEvent, ParticleDeathEvent,
};
use crate::kill::{kill_expired, kill_expired_with_events};
use crate::lod::lod_spawn_scale;
use crate::modifier::{Modifier, ModifierContext};
use crate::rng::Rng;
use crate::spawn::{spawn_bursts, spawn_pending, spawn_rate, SpawnParams, SpawnTransform};
use crate::sub_emitter::TriggerPoint;

include!("simulate/collision.rs");
include!("simulate/core.rs");
include!("simulate/culling.rs");
include!("simulate/systems.rs");
#[cfg(test)]
#[path = "tests/simulate/mod.rs"]
mod tests;
