//! Fixtures and stepping helpers shared by the unit tests.

use crate::budget::VfxBudget;
use crate::compiled::CompiledEffect;
use crate::effect::{EmitterShapeDesc, ParticleEffect};
#[cfg(any(feature = "particles2d", feature = "particles3d"))]
use crate::emitter::ParticleSystemExt;
use crate::events::CollisionProvider;
use crate::mesh_source::SurfaceSamples;
use crate::simulate::StepInputs;
use crate::space::{EmitterTransform, SimVec};
use crate::value::ParticleValue;

/// A `Point` effect emitting `rate` particles per second, each living
/// `lifetime` seconds without moving, capped at 1000 particles.
pub(crate) fn rate_effect(rate: f32, lifetime: f32) -> ParticleEffect {
    let mut effect = ParticleEffect::default();
    effect.emission.rate_over_time = ParticleValue::constant(rate);
    effect.initial.lifetime = ParticleValue::constant(lifetime);
    effect.initial.speed = ParticleValue::constant(0.0);
    effect.lifecycle.max_particles = 1000;
    effect.shape = EmitterShapeDesc::Point;
    effect
}

/// An emitter component the tests step directly.
pub(crate) trait TestEmitter {
    type V: SimVec;

    /// Run one step against a compiled effect.
    fn run(&mut self, effect: &CompiledEffect, dt: f32, inputs: StepInputs<'_, Self::V>);

    /// The authored seed.
    fn authored_seed(&self) -> u64;

    /// The particle cap for an effect capped at `effect_max`.
    fn cap(&self, effect_max: u32) -> u32;
}

macro_rules! impl_test_emitter {
    ($name:ty, $vec:ty) => {
        impl TestEmitter for $name {
            type V = $vec;

            fn run(&mut self, effect: &CompiledEffect, dt: f32, inputs: StepInputs<'_, $vec>) {
                self.simulate_compiled(effect, dt, inputs);
            }

            fn authored_seed(&self) -> u64 {
                self.seed
            }

            fn cap(&self, effect_max: u32) -> u32 {
                self.capacity_for(effect_max)
            }
        }
    };
}

#[cfg(feature = "particles3d")]
impl_test_emitter!(crate::particles3d::CpuParticleSystem3D, glam::Vec3);
#[cfg(feature = "particles2d")]
impl_test_emitter!(crate::particles2d::CpuParticleSystem2D, glam::Vec2);

/// What one test step runs against besides the emitter and its effect.
pub(crate) struct Env<'a, V: SimVec> {
    pub transform: EmitterTransform<V>,
    pub distance: Option<f32>,
    pub visible: bool,
    pub budget: Option<&'a mut VfxBudget>,
    pub mesh: Option<&'a dyn SurfaceSamples>,
    pub collision: Option<&'a dyn CollisionProvider>,
}

impl<V: SimVec> Env<'_, V> {
    /// An unrotated emitter at `position`: full detail, in view, nothing else.
    pub(crate) fn at(position: V) -> Self {
        Self {
            transform: EmitterTransform::new(position, V::Rotation::default()),
            distance: None,
            visible: true,
            budget: None,
            mesh: None,
            collision: None,
        }
    }
}

/// Step `emitter` once against `effect`, compiled for this step.
pub(crate) fn step_env<E: TestEmitter>(
    emitter: &mut E,
    effect: &ParticleEffect,
    dt: f32,
    env: Env<'_, E::V>,
) {
    let compiled = CompiledEffect::compile(effect);
    let inputs = StepInputs {
        owner: acacia_core::Entity::PLACEHOLDER,
        transform: env.transform,
        seed: emitter.authored_seed(),
        capacity: emitter.cap(compiled.lifecycle.max_particles),
        distance: env.distance,
        visible: env.visible,
        budget: env.budget,
        mesh: env.mesh,
        collision: env.collision,
    };
    emitter.run(&compiled, dt, inputs);
}

/// [`step_env`] with the inputs spelled out positionally.
#[cfg(feature = "particles3d")]
#[allow(clippy::too_many_arguments)]
pub(crate) fn step_with<E: TestEmitter>(
    emitter: &mut E,
    effect: &ParticleEffect,
    dt: f32,
    position: E::V,
    distance: Option<f32>,
    visible: bool,
    budget: Option<&mut VfxBudget>,
    mesh: Option<&dyn SurfaceSamples>,
) {
    let mut env = Env::at(position);
    env.distance = distance;
    env.visible = visible;
    env.budget = budget;
    env.mesh = mesh;
    step_env(emitter, effect, dt, env);
}

/// [`step_with`] plus a collision provider.
#[cfg(feature = "particles3d")]
#[allow(clippy::too_many_arguments)]
pub(crate) fn step_colliding<E: TestEmitter>(
    emitter: &mut E,
    effect: &ParticleEffect,
    dt: f32,
    position: E::V,
    distance: Option<f32>,
    visible: bool,
    budget: Option<&mut VfxBudget>,
    mesh: Option<&dyn SurfaceSamples>,
    collision: Option<&dyn CollisionProvider>,
) {
    let mut env = Env::at(position);
    env.distance = distance;
    env.visible = visible;
    env.budget = budget;
    env.mesh = mesh;
    env.collision = collision;
    step_env(emitter, effect, dt, env);
}

pub(crate) fn shader_library() -> acacia_shader::ShaderLibrary {
    let registry = acacia_shader_aot::ENGINE_SHADER_REGISTRIES
        .iter()
        .find(|(owner, _)| *owner == "acacia-vfx")
        .expect("the engine compiler registers VFX");
    acacia_shader_aot::build_shader_library(
        std::slice::from_ref(registry),
        &[acacia_shader_aot::ShaderBackend::Wgpu],
    )
    .expect("the VFX packages bake")
}
