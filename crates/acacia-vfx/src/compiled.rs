//! A [`ParticleEffect`] lowered for simulation.
//!
//! Compiling bakes every curve and gradient into a shared lookup-table atlas
//! (the same 64-tap tables the GPU samples), resolves each parameter binding
//! to a slot, lowers the modifiers into ops in authored order, and records
//! what the particle buffer must carry. Both backends run the compiled form,
//! so an effect is compiled once per asset revision and shared through
//! [`CompiledEffectCache`].

use std::collections::HashMap;
use std::sync::{Arc, Weak};

use acacia_core::{AssetId, Resource};
use glam::{EulerRot, Quat, UVec2, Vec2, Vec3, Vec4};

use crate::budget::CullingConfig;
use crate::buffer::TRAIL_SAMPLES;
use crate::curve::{Curve, Gradient};
use crate::effect::{
    EmitFrom, EmitterShapeDesc, InheritModeDesc, ModifierDesc, ParticleEffect, RenderConfig,
    RenderMode, ShapeOptions, SimulationSpace, SubEmitterDesc,
};
use crate::events::{CollisionConfig, CollisionMode, EventConfig, ParticleDimension};
use crate::lod::LodConfig;
use crate::mesh_source::SurfaceSamples;
use crate::parameters::ParameterDecl;
use crate::random::{ParticleRandom, channel};
use crate::space::SimVec;
use crate::sub_emitter::{AuthoredEvents, authored_events};
use crate::validate::{EffectReport, ValidationTarget, capability_errors, validate_effect};
use crate::value::{ParticleColor, ParticleValue, RandomMode, ValueType};

include!("compiled/lut.rs");
include!("compiled/values.rs");
include!("compiled/shape.rs");
include!("compiled/ops.rs");

/// When and how much an effect emits.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CompiledLifecycle {
    /// Length of one emission cycle; `None` emits forever.
    pub duration: Option<f32>,
    pub looping: bool,
    pub start_delay: CompiledValue<f32>,
    /// Simulate one full cycle when playback starts (looping, finite only).
    pub prewarm: bool,
    /// Particles live in the emitter's frame.
    pub local: bool,
    pub max_particles: u32,
}

/// One authored burst.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CompiledBurst {
    /// Seconds after the cycle starts.
    pub time: f32,
    pub count: CompiledValue<f32>,
    /// Fires per cycle; `0` repeats for the rest of the cycle.
    pub cycles: u32,
    pub interval: f32,
    pub probability: f32,
}

/// The values every particle is born with.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CompiledInitial {
    pub lifetime: CompiledValue<f32>,
    pub speed: CompiledValue<f32>,
    pub size: CompiledValue<f32>,
    pub rotation: CompiledValue<f32>,
    pub angular_velocity: CompiledValue<f32>,
    pub color: CompiledColor,
}

/// The optional per-particle arrays an effect needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct BufferLayout {
    pub color: bool,
    pub size: bool,
    pub rotation: bool,
    pub angular_velocity: bool,
    pub frame: bool,
    pub trail: bool,
}

/// An effect ready to simulate.
#[derive(Debug, Clone)]
pub(crate) struct CompiledEffect {
    pub luts: LutAtlas,
    /// The parameters the effect declares, in declaration order.
    pub parameters: Arc<[ParameterDecl]>,
    /// Each parameter's default, packed, in declaration order.
    pub default_parameters: Vec<Vec4>,
    pub lifecycle: CompiledLifecycle,
    pub rate_over_time: CompiledValue<f32>,
    pub rate_over_distance: CompiledValue<f32>,
    pub bursts: Vec<CompiledBurst>,
    pub shape: CompiledShape,
    pub initial: CompiledInitial,
    pub ops: CompiledOps,
    pub layout: BufferLayout,
    // Only the GPU backend reads it.
    #[cfg_attr(
        not(any(feature = "particles2d", feature = "particles3d")),
        allow(dead_code)
    )]
    pub render: RenderConfig,
    /// A trail ribbon's width along its length, in multiples of the size.
    pub trail_width: CompiledValue<f32>,
    /// Seconds between a trail's recorded samples.
    pub trail_interval: f32,
    pub collision: CollisionConfig,
    pub events: EventConfig,
    pub lod: Option<LodConfig>,
    pub culling: CullingConfig,
    pub sub_emitters: Vec<SubEmitterDesc>,
    /// Which particle events the sub-emitters release on.
    pub fires: AuthoredEvents,
    /// The longest a particle can live, or `None` when a parameter decides.
    #[cfg_attr(
        not(any(feature = "particles2d", feature = "particles3d")),
        allow(dead_code)
    )]
    pub max_lifetime: Option<f32>,
    pub report: EffectReport,
}

fn sanitized(value: f32, fallback: f32) -> f32 {
    if value.is_finite() { value } else { fallback }
}

impl CompiledEffect {
    /// Compile `effect`. Authoring errors (see [`crate::validate`]) are kept in
    /// [`report`](Self::report); the values they affect fall back to defaults.
    pub(crate) fn compile(effect: &ParticleEffect) -> Self {
        let report = validate_effect(effect);
        let params = &effect.parameters;
        let mut luts = LutAtlas::default();
        let lifecycle = CompiledLifecycle {
            duration: effect.lifecycle.cycle_length(),
            looping: effect.lifecycle.looping,
            start_delay: CompiledValue::compile(
                &effect.lifecycle.start_delay,
                &mut luts,
                params,
                0.0,
            ),
            prewarm: effect.lifecycle.prewarm
                && effect.lifecycle.looping
                && effect.lifecycle.cycle_length().is_some(),
            local: effect.lifecycle.simulation_space == SimulationSpace::Local,
            max_particles: effect.lifecycle.max_particles,
        };
        let emission = &effect.emission;
        let rate_over_time =
            CompiledValue::compile(&emission.rate_over_time, &mut luts, params, 0.0);
        let rate_over_distance =
            CompiledValue::compile(&emission.rate_over_distance, &mut luts, params, 0.0);
        let bursts = emission
            .bursts
            .iter()
            .map(|burst| CompiledBurst {
                time: sanitized(burst.time, 0.0).max(0.0),
                count: CompiledValue::compile(&burst.count, &mut luts, params, 0.0),
                cycles: burst.cycles,
                interval: sanitized(burst.interval, 0.0).max(0.0),
                probability: sanitized(burst.probability, 1.0).clamp(0.0, 1.0),
            })
            .collect();
        let init = &effect.initial;
        let initial = CompiledInitial {
            lifetime: CompiledValue::compile(&init.lifetime, &mut luts, params, 1.0),
            speed: CompiledValue::compile(&init.speed, &mut luts, params, 0.0),
            size: CompiledValue::compile(&init.size, &mut luts, params, 1.0),
            rotation: CompiledValue::compile(&init.rotation, &mut luts, params, 0.0),
            angular_velocity: CompiledValue::compile(
                &init.angular_velocity,
                &mut luts,
                params,
                0.0,
            ),
            color: CompiledColor::compile(&init.color, &mut luts, params, Vec4::ONE),
        };
        let ops = CompiledOps::compile(&effect.modifiers, &mut luts, params);
        let trail = &effect.render.trail;
        let trail_width = CompiledValue::compile(&trail.width, &mut luts, params, 1.0);
        let trail_interval = sanitized(trail.lifetime, 0.0).max(0.0) / (TRAIL_SAMPLES - 1) as f32;
        let layout = BufferLayout {
            color: initial.color.as_constant() != Some(Vec4::ONE)
                || ops.any(|op| matches!(op, Op::Color { .. })),
            size: initial.size.as_constant() != Some(1.0)
                || ops.any(|op| matches!(op, Op::Size { .. })),
            rotation: initial.rotation.as_constant() != Some(0.0)
                || initial.angular_velocity.as_constant() != Some(0.0)
                || ops.any(|op| matches!(op, Op::Rotation { .. })),
            angular_velocity: initial.angular_velocity.as_constant() != Some(0.0),
            frame: ops.any(|op| matches!(op, Op::TextureSheet { .. })),
            trail: effect.render.mode == RenderMode::Trail,
        };
        let max_lifetime = initial.lifetime.max_abs(&luts);
        let default_parameters = params.iter().map(|decl| decl.default.to_vec4()).collect();
        Self {
            parameters: Arc::from(params.as_slice()),
            default_parameters,
            lifecycle,
            rate_over_time,
            rate_over_distance,
            bursts,
            shape: CompiledShape::compile(&effect.shape, &effect.shape_options),
            initial,
            ops,
            layout,
            render: effect.render.clone(),
            trail_width,
            trail_interval,
            collision: effect.collision,
            events: effect.events,
            lod: effect.lod,
            culling: effect.culling,
            sub_emitters: effect.sub_emitters.clone(),
            fires: authored_events(&effect.sub_emitters),
            max_lifetime,
            luts,
            report,
        }
    }

    /// Whether particles query the physics world as they move.
    pub(crate) fn queries_world(&self) -> bool {
        self.collision.mode == CollisionMode::World
            && (self.collision.response || self.events.collision || self.fires.collision)
    }

    /// The emission-cycle progress (`0..1`) after `cycle_time` seconds of a
    /// cycle; `0` for an effect that emits forever.
    pub(crate) fn cycle_progress(&self, cycle_time: f32) -> f32 {
        match self.lifecycle.duration {
            Some(duration) => (cycle_time / duration).clamp(0.0, 1.0),
            None => 0.0,
        }
    }
}

/// The compiled form of every loaded effect, keyed by asset id.
///
/// An entry is reused while it was compiled from the very `Arc` the asset
/// server holds; a reload swaps the `Arc` and the next lookup recompiles.
#[derive(Debug, Default)]
pub struct CompiledEffectCache {
    entries: HashMap<AssetId, CacheEntry>,
}

#[derive(Debug)]
struct CacheEntry {
    source: Weak<ParticleEffect>,
    compiled: Arc<CompiledEffect>,
    /// The targets whose capability errors were already reported.
    reported: Vec<ValidationTarget>,
}

impl Resource for CompiledEffectCache {}

impl CompiledEffectCache {
    /// The compiled form of `effect`, the asset `id`.
    pub(crate) fn get(&mut self, id: AssetId, effect: &Arc<ParticleEffect>) -> Arc<CompiledEffect> {
        if let Some(entry) = self.entries.get(&id)
            && std::ptr::eq(entry.source.as_ptr(), Arc::as_ptr(effect))
        {
            return Arc::clone(&entry.compiled);
        }
        let compiled = Arc::new(CompiledEffect::compile(effect));
        for diagnostic in compiled.report.errors() {
            tracing::warn!(effect = %id, %diagnostic, "particle effect error");
        }
        self.entries.insert(
            id,
            CacheEntry {
                source: Arc::downgrade(effect),
                compiled: Arc::clone(&compiled),
                reported: Vec::new(),
            },
        );
        compiled
    }

    /// Warn, once per effect and target, about the features of `effect` (the
    /// asset `id`, already compiled by [`get`](Self::get)) that `target`
    /// does not run. The runtime skips them.
    pub(crate) fn report_capabilities(
        &mut self,
        id: AssetId,
        effect: &ParticleEffect,
        target: ValidationTarget,
    ) {
        let Some(entry) = self.entries.get_mut(&id) else {
            return;
        };
        if entry.reported.contains(&target) {
            return;
        }
        entry.reported.push(target);
        for diagnostic in capability_errors(effect, Some(&entry.compiled), target) {
            tracing::warn!(
                effect = %id,
                %diagnostic,
                "particle effect feature not run by this emitter's backend; it is skipped"
            );
        }
    }

    /// Drop entries whose asset is no longer loaded.
    pub fn prune(&mut self) {
        self.entries
            .retain(|_, entry| entry.source.strong_count() > 0);
    }
}

#[cfg(test)]
#[path = "tests/compiled/mod.rs"]
mod tests;
