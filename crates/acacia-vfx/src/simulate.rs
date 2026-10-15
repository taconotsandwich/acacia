//! The CPU particle simulation step and its ECS systems.
//!
//! [`simulate_emitter`] advances one emitter: its lifecycle timeline plans
//! the step's spawns, new particles are born, every particle ages, the
//! effect's ops run in authored order, motion integrates (with swept world
//! collision when the effect asks for it), trails record, and particles
//! whose `age >= lifetime` retire.
//!
//! Two thin generic ECS systems — `particle_simulate_3d` and
//! `particle_simulate_2d`, one instance per particle system type — resolve
//! each emitter's [`ParticleEffect`] through the [`AssetServer`], fetch its
//! compiled form from the `CompiledEffectCache`, read its world transform,
//! and step it. Each instance queries its own component, so they never
//! alias.

use std::sync::Arc;

use acacia_app::Time;
use acacia_core::{AssetId, Entity};
#[cfg(feature = "particles2d")]
use acacia_ecs::GlobalTransform2D;
#[cfg(feature = "particles3d")]
use acacia_ecs::GlobalTransform3D;
use acacia_ecs::{Active, Commands, EventWriter, IncludeInactive, Query, Res, ResMut};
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
#[cfg(feature = "particles2d")]
use glam::Vec2;
use glam::{Vec3, Vec4};

use crate::budget::{should_simulate_while_culled, VfxBudget};
use crate::buffer::{ParticleBuffer, ParticleInit, MAX_PARTICLE_CAPACITY};
use crate::compiled::{sheet_frame, CompiledEffect, CompiledEffectCache, EvalContext, Op};
use crate::effect::ParticleEffect;
#[cfg(feature = "particles2d")]
use crate::emitter::{CpuParticleSystem2D, GpuParticleSystem2D};
#[cfg(feature = "particles3d")]
use crate::emitter::{CpuParticleSystem3D, GpuParticleSystem3D};
use crate::emitter::{
    EmitParams, EmitterCore, FinishedAction, ParticleBackend, ParticleSystemComponent, PlanInputs,
    RunState, StepScratch,
};
use crate::events::{
    CollisionConfig, CollisionProvider, ParticleCollisionEvent, ParticleDeathEvent,
    ParticleDimension, ParticleSystemFinishedEvent,
};
use crate::lod::lod_spawn_scale;
use crate::parameters::ParameterOverrides;
use crate::random::{channel, fold_seed, particle_seed, ParticleRandom};
use crate::space::{EmitterTransform, SimFrame, SimVec, SurfaceSamples};
use crate::sub_emitter::TriggerPoint;
use crate::validate::ValidationTarget;

include!("simulate/collision.rs");
include!("simulate/core.rs");
include!("simulate/execute.rs");
include!("simulate/providers.rs");
include!("simulate/culling.rs");
include!("simulate/systems.rs");
#[cfg(test)]
#[path = "tests/simulate/mod.rs"]
mod tests;
