use super::*;
use crate::effect::{Burst, EmitterShapeDesc};
#[cfg(feature = "particles3d")]
use crate::effect::{GravityModifier, MeshRef, ModifierDesc, RenderMode};
use crate::events::CollisionMode;
#[cfg(feature = "particles2d")]
use crate::particles2d::{CpuParticleSystem2D, GpuParticleSystem2D};
#[cfg(feature = "particles3d")]
use crate::particles3d::{CpuParticleSystem3D, GpuParticleSystem3D};
use crate::test_support::{Env, step_env};
#[cfg(feature = "particles3d")]
use crate::test_support::{step_colliding, step_with};
use crate::value::ParticleValue;
use acacia_core::{AssetId, Entity};
use acacia_loader::Handle;
#[cfg(feature = "particles3d")]
use glam::Quat;

/// Step the helper directly via the emitter's `simulate_step` (no World).
#[cfg(feature = "particles3d")]
fn step_3d(emitter: &mut CpuParticleSystem3D, effect: &ParticleEffect, dt: f32, pos: Vec3) {
    emitter.simulate_step(effect, dt, pos, Quat::IDENTITY);
}

fn point_effect(spawn_rate: f32, lifetime: f32) -> ParticleEffect {
    crate::test_support::rate_effect(spawn_rate, lifetime)
}

#[cfg(feature = "particles3d")]
include!("basic.rs");
#[cfg(feature = "particles3d")]
include!("budget_events.rs");
include!("collision.rs");
include!("culling.rs");
#[cfg(feature = "particles3d")]
include!("random_mesh.rs");
include!("finished.rs");
include!("sync.rs");
#[cfg(feature = "particles3d")]
mod global_budget;
#[cfg(any(feature = "particles3d", feature = "particles2d"))]
mod invalidation;
include!("fixed_steps.rs");
