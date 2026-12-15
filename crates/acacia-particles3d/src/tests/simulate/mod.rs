use crate::culling::emitter_lod_inputs_3d;
use crate::simulate::particle_simulate_3d;
use crate::{CpuParticleSystem3D, ParticleCollisionEvent3D, ParticleDeathEvent3D, ParticleSystemFinishedEvent3D};
use acacia_app::Time;
use acacia_core::AssetState;
use acacia_core::{AssetId, Entity};
use acacia_ecs::{IntoSystem, System, World, WorldTransform3D};
use acacia_loader::AssetServer;
use acacia_render3d::Camera3D;
use acacia_vfx::unstable::component_kit::CompiledEffectCache;
use acacia_vfx::{ParticleEffect, ParticleFinishedAction, ParticleValue};
use glam::Vec3;

fn point_effect(rate: f32, lifetime: f32) -> ParticleEffect {
    let mut effect = ParticleEffect::default();
    effect.emission.rate_over_time = ParticleValue::constant(rate);
    effect.initial.lifetime = ParticleValue::constant(lifetime);
    effect.initial.speed = ParticleValue::constant(0.0);
    effect.lifecycle.max_particles = 1000;
    effect
}

include!("culling.rs");
include!("finished.rs");
include!("sync.rs");

include!("mesh.rs");
