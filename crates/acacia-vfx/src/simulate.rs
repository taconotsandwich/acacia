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

use acacia_core::AssetState;
use acacia_core::{AssetId, Entity};
use acacia_ecs::{Commands, EventWriter, IncludeInactive, Query, ResMut};
use acacia_loader::AssetServer;
use glam::{Vec3, Vec4};

use crate::budget::{VfxBudget, should_simulate_while_culled};
use crate::buffer::{MAX_PARTICLE_CAPACITY, ParticleBuffer, ParticleInit};
use crate::compiled::{CompiledEffect, CompiledEffectCache, EvalContext, Op, sheet_frame};
use crate::effect::ParticleEffect;
use crate::emitter::{
    EmitParams, EmitterCore, FinishedAction, ParticleBackend, ParticleSystemComponent, ParticleSystemExt, PlanInputs,
    RunState, StepScratch,
};
use crate::events::kit::ParticleEvents;
use crate::events::{CollisionConfig, CollisionHit, CollisionProvider, ParticleDimension};
use crate::lod::lod_spawn_scale;
use crate::mesh_source::SurfaceSamples;
use crate::parameters::ParameterOverrides;
use crate::random::{ParticleRandom, channel, fold_seed, particle_seed};
use crate::space::{EmitterTransform, SimFrame, SimVec};
use crate::sub_emitter::TriggerPoint;
use crate::validate::ValidationTarget;

include!("simulate/collision.rs");
include!("simulate/core.rs");
include!("simulate/execute.rs");
include!("simulate/culling.rs");
include!("simulate/systems.rs");
include!("simulate/frame.rs");
#[cfg(test)]
#[path = "tests/simulate/mod.rs"]
mod tests;
