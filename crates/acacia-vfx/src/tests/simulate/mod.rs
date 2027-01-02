use acacia_core::engine::{ToGlam, ToScript};
use std::sync::Arc;

use acacia_app::Time;
use acacia_core::{AssetId, AssetRef, AssetState, Entity, Quaternion, Vector2, Vector3};
use acacia_ecs::WorldTransform3D;
use acacia_loader::AssetServer;

use crate::buffer::ParticleBuffer;
use crate::compiled::{CompiledEffect, CompiledEffectCache};
use crate::effect::{Burst, EmitterShapeDesc, GravityModifier, ModifierDesc, ParticleEffect, RenderMode};
use crate::emitter::core::EmitterCore;
use crate::emitter::runtime::{ParticleSystemComponent, ParticleSystemExt};
use crate::events::{CollisionConfig, CollisionHit, CollisionMode, CollisionProvider};
use crate::space::EmitterTransform;
use crate::test_support::components::{TestCpuSystem, TestCpuSystem2D, TestGpuSystem, TestGpuSystem2D};
use crate::test_support::systems::simulate_fixture;
use crate::test_support::{Env, step_colliding, step_env, step_with};
use crate::value::ParticleValue;

use super::core::{MAX_DELTA_SECS, MAX_FIXED_STEPS, PREWARM_STEP, fixed_steps};
use super::culling::emitter_bounding_radius;

/// Step the helper directly via the emitter's `simulate_step` (no World).
fn step_3d(emitter: &mut TestCpuSystem, effect: &ParticleEffect, dt: f32, pos: Vector3) {
    emitter.simulate_step(effect, dt, pos, Quaternion::IDENTITY).unwrap();
}

fn point_effect(spawn_rate: f32, lifetime: f32) -> ParticleEffect {
    crate::test_support::rate_effect(spawn_rate, lifetime)
}

include!("basic.rs");
include!("budget_events.rs");
include!("collision.rs");
include!("culling.rs");
include!("random_mesh.rs");
mod global_budget;
mod invalidation;
include!("fixed_steps.rs");
