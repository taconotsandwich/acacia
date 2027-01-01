use crate::culling::emitter_lod_inputs_3d;
use crate::simulate::particle_simulate_3d;
use crate::{CpuParticleSystem3D, ParticleCollisionEvent3D, ParticleDeathEvent3D, ParticleSystemFinishedEvent3D};
use acacia_app::Time;
use acacia_core::engine::ToGlam;
use acacia_core::{AssetId, AssetState, Entity, Vector3};
use acacia_ecs::{IntoSystem, System, World, WorldTransform3D};
use acacia_loader::AssetServer;
use acacia_render3d::Camera3D;
use acacia_vfx::engine::component_kit::CompiledEffectCache;
use acacia_vfx::{ParticleEffect, ParticleFinishedAction, ParticleValue};

fn point_effect(rate: f32, lifetime: f32) -> ParticleEffect {
    let mut effect = ParticleEffect::default();
    acacia_vfx::engine::effect::emission_mut(&mut effect).rate_over_time = ParticleValue::constant(rate);
    acacia_vfx::engine::effect::initial_mut(&mut effect).lifetime = ParticleValue::constant(lifetime);
    acacia_vfx::engine::effect::initial_mut(&mut effect).speed = ParticleValue::constant(0.0);
    acacia_vfx::engine::effect::lifecycle_mut(&mut effect).max_particles = 1000;
    effect
}

include!("culling.rs");
include!("finished.rs");
include!("sync.rs");

include!("mesh.rs");
