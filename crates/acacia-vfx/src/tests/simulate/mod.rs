use super::*;
use crate::effect::{Burst, EmitterShapeDesc};
use crate::effect::{GravityModifier, ModifierDesc, RenderMode};
use crate::events::CollisionMode;
#[cfg(feature = "particles2d")]
use crate::particles2d::{CpuParticleSystem2D, GpuParticleSystem2D};
use crate::test_support::components::{TestCpuSystem, TestGpuSystem};
use crate::test_support::systems::simulate_fixture;
use crate::test_support::{Env, step_env};
use crate::test_support::{step_colliding, step_with};
use crate::value::ParticleValue;
use acacia_app::Time;
use acacia_core::{AssetId, Entity};
use acacia_ecs::GlobalTransform3D;
use acacia_loader::Handle;
use glam::Quat;

/// Step the helper directly via the emitter's `simulate_step` (no World).
fn step_3d(emitter: &mut TestCpuSystem, effect: &ParticleEffect, dt: f32, pos: Vec3) {
    emitter.simulate_step(effect, dt, pos, Quat::IDENTITY);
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
