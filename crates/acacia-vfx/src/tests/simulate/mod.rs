use super::*;
use crate::effect::{Burst, EmitterShapeDesc, GravityModifier, MeshRef, ModifierDesc, RenderMode};
use crate::emitter::ParticleSystem3D;
use crate::events::CollisionMode;
use crate::test_support::{step_colliding, step_env, step_with, Env};
use crate::value::ParticleValue;
use acacia_core::{AssetId, Entity};
use acacia_loader::Handle;
use glam::Quat;

/// Step the helper directly via the emitter's `simulate_step` (no World).
fn step_3d(emitter: &mut ParticleSystem3D, effect: &ParticleEffect, dt: f32, pos: Vec3) {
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
include!("finished.rs");
