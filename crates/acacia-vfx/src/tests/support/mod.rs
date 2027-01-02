//! Fixtures and stepping helpers shared by the unit tests.

pub(crate) mod components;
pub(crate) mod events;
pub(crate) mod systems;

use crate::budget::VfxBudget;
use crate::compiled::CompiledEffect;
use crate::effect::{EmitterShapeDesc, ParticleEffect};
use crate::emitter::runtime::ParticleSystemExt;
use crate::events::CollisionProvider;
use crate::mesh_source::SurfaceSamples;
use crate::simulate::core::StepInputs;
use crate::space::{EmitterTransform, SimVec};
use crate::value::ParticleValue;
use acacia_core::engine::EntityBits;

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
                self.seed()
            }

            fn cap(&self, effect_max: u32) -> u32 {
                self.capacity_for(effect_max)
            }
        }
    };
}

impl_test_emitter!(crate::test_support::components::TestCpuSystem, acacia_core::Vector3);
impl_test_emitter!(crate::test_support::components::TestCpuSystem2D, acacia_core::Vector2);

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
pub(crate) fn step_env<E: TestEmitter>(emitter: &mut E, effect: &ParticleEffect, dt: f32, env: Env<'_, E::V>) {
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
    acacia_shader_aot::build_shader_library(
        &[("acacia-vfx", crate::shader_registry::SHADER_VARIANT_SETS)],
        &[acacia_core::ShaderBackend::Wgpu],
    )
    .expect("the VFX packages bake")
}

/// The level and message of each `tracing` event emitted on this thread while `run` runs.
pub(crate) fn logged(run: impl FnOnce()) -> Vec<(tracing::Level, String)> {
    use std::cell::RefCell;
    use std::sync::Once;

    thread_local! {
        static CAPTURED: RefCell<Option<Vec<(tracing::Level, String)>>> = const { RefCell::new(None) };
    }
    struct Logs;
    impl tracing::Subscriber for Logs {
        fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
            true
        }
        fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }
        fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
        fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
        fn event(&self, event: &tracing::Event<'_>) {
            struct Message(String);
            impl tracing::field::Visit for Message {
                fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                    if field.name() == "message" {
                        self.0 = format!("{value:?}");
                    }
                }
            }
            CAPTURED.with_borrow_mut(|captured| {
                if let Some(captured) = captured {
                    let mut message = Message(String::new());
                    event.record(&mut message);
                    captured.push((*event.metadata().level(), message.0));
                }
            });
        }
        fn enter(&self, _: &tracing::span::Id) {}
        fn exit(&self, _: &tracing::span::Id) {}
    }

    static INSTALL: Once = Once::new();
    INSTALL.call_once(|| tracing::subscriber::set_global_default(Logs).unwrap());
    CAPTURED.set(Some(Vec::new()));
    run();
    CAPTURED.take().unwrap()
}
