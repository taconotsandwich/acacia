use crate::test_support::events::TestEvents;
use acacia_app::{SortLayer, SortOrder};
use acacia_core::engine::ToGlam;
use acacia_core::{AssetRef, Quaternion, Vector3};
use acacia_loader::Handle;

use crate::engine::component_kit::{EmitterCore, ParticleSystemComponent};
use crate::{
    Particle, ParticleBackend, ParticleEffect, ParticleEmitParams, ParticleFinishedAction, ParticleParameterOverrides,
    ParticleParameters, ParticleParametersMut, ParticleSeedMode, ParticleStopBehavior, ParticleSystemState,
};

#[allow(dead_code)]
mod fixture_systems {
    use super::*;
    crate::define_particle_system! {
        TestCpuSystem, Vector3, Quaternion, Vector3, "fixture", Cpu,
        events = TestEvents
    }

    crate::define_particle_system! {
        TestGpuSystem, Vector3, Quaternion, Vector3, "fixture", Gpu,
        events = TestEvents
    }

    crate::define_particle_system_handle! {
        TestSystem, TestCpuSystem, TestGpuSystem, Vector3, Quaternion, Vector3, "fixture"
    }
}
pub(crate) use fixture_systems::{TestCpuSystem, TestGpuSystem, TestSystem};

pub(crate) type TestParticle = Particle<Vector3, Quaternion, Vector3>;
pub(crate) type TestEmitParams = ParticleEmitParams<Vector3, Quaternion, Vector3>;

pub(crate) fn register_gpu_executor(world: &mut acacia_ecs::World) {
    crate::engine::component_kit::register_gpu_particle_system::<TestCpuSystem, TestGpuSystem>(
        world,
        |world, entity| {
            world
                .get_component::<acacia_ecs::WorldTransform3D>(entity)
                .map_or((Vector3::ZERO, Quaternion::IDENTITY), |t| (t.position(), t.rotation()))
        },
        |_| u32::MAX,
    );
}

pub(crate) fn register_view(world: &mut acacia_ecs::World) {
    use crate::engine::component_kit::{VfxViewCamera, VfxViewDescriptor, register_vfx_view};
    register_vfx_view::<TestCpuSystem, TestGpuSystem>(
        world,
        VfxViewDescriptor {
            camera: |_| VfxViewCamera {
                position: Vector3::ZERO.to_glam(),
                facing: Vector3::UNIT_Z.to_glam(),
                mask: u32::MAX,
                depth_view_projection: None,
            },
            uniform: |_| None,
            output_rect: |_, native, _, _| Some(native),
            emitter_position: |world, entity| {
                world
                    .get_component::<acacia_ecs::WorldTransform3D>(entity)
                    .map_or(Vector3::ZERO.to_glam(), |t| t.position().to_glam())
            },
            prepare_draw_order: |_| {},
        },
    );
}

macro_rules! planar_fixture {
    ($name:ident, $backend:ident) => {
        #[derive(Debug, Clone, acacia_ecs::Component)]
        #[component(enableable)]
        pub(crate) struct $name {
            pub(crate) effect: AssetRef<ParticleEffect>,
            pub(crate) seed: u64,
            pub(crate) max_particles: u32,
            pub(crate) sort_layer: SortLayer,
            pub(crate) sort_order: SortOrder,
            clock: acacia_core::ClockId,
            parameter_overrides: ParticleParameterOverrides,
            core: EmitterCore<acacia_core::Vector2, TestEvents>,
        }

        impl Default for $name {
            fn default() -> Self {
                Self {
                    effect: AssetRef::nil(),
                    seed: 0,
                    max_particles: 0,
                    sort_layer: SortLayer::new(0),
                    sort_order: SortOrder::new(0),
                    clock: acacia_core::ClockId::GAME,
                    parameter_overrides: ParticleParameterOverrides::default(),
                    core: EmitterCore::default(),
                }
            }
        }

        impl ParticleSystemComponent for $name {
            type Vec = acacia_core::Vector2;
            type Events = TestEvents;
            const BACKEND: ParticleBackend = ParticleBackend::$backend;

            fn effect_ref(&self) -> AssetRef<ParticleEffect> {
                self.effect
            }
            fn authored_seed(&self) -> u64 {
                self.seed
            }
            fn seed_mode(&self) -> ParticleSeedMode {
                ParticleSeedMode::Fixed
            }
            fn max_particles(&self) -> u32 {
                self.max_particles
            }
            fn simulation_speed(&self) -> f32 {
                1.0
            }
            fn clock(&self) -> acacia_core::ClockId {
                self.clock
            }
            fn set_clock(&mut self, clock: acacia_core::ClockId) {
                self.clock = clock;
            }
            fn sort_layer(&self) -> SortLayer {
                self.sort_layer
            }
            fn sort_order(&self) -> SortOrder {
                self.sort_order
            }
            fn finished_action(&self) -> ParticleFinishedAction {
                ParticleFinishedAction::None
            }
            fn parameter_overrides(&self) -> &ParticleParameterOverrides {
                &self.parameter_overrides
            }
            fn parameter_overrides_mut(&mut self) -> &mut ParticleParameterOverrides {
                &mut self.parameter_overrides
            }
            fn core(&self) -> &EmitterCore<Self::Vec, Self::Events> {
                &self.core
            }
            fn parts_mut(
                &mut self,
            ) -> (
                &mut ParticleParameterOverrides,
                &mut EmitterCore<Self::Vec, Self::Events>,
            ) {
                (&mut self.parameter_overrides, &mut self.core)
            }
        }

        impl $name {
            #[allow(dead_code)]
            pub(crate) fn seed(&self) -> u64 {
                self.seed
            }

            #[allow(dead_code)]
            pub(crate) fn set_max_particles(&mut self, max_particles: u32) {
                self.max_particles = max_particles;
            }

            pub(crate) fn emit(&mut self, count: u32) {
                crate::emitter::system::emit(self, count);
            }

            pub(crate) fn simulate_step(
                &mut self,
                effect: &ParticleEffect,
                dt: f32,
                position: acacia_core::Vector2,
                rotation: f32,
            ) -> Result<(), crate::ParticleSystemError> {
                crate::emitter::system::simulate_step(self, effect, dt, position, rotation)
            }
        }
    };
}

planar_fixture!(TestCpuSystem2D, Cpu);
planar_fixture!(TestGpuSystem2D, Gpu);

impl TestCpuSystem2D {
    pub(crate) fn from_ref(effect: AssetRef<ParticleEffect>) -> Self {
        Self {
            effect,
            ..Default::default()
        }
    }

    pub(crate) fn particle_count(&self) -> u32 {
        crate::emitter::system::particle_count(self)
    }

    pub(crate) fn sub_emitter_particle_count(&self) -> u32 {
        crate::emitter::system::sub_emitter_particle_count(self)
    }
}

pub(crate) fn register_view_2d(world: &mut acacia_ecs::World) {
    use crate::engine::component_kit::{VfxViewCamera, VfxViewDescriptor, register_vfx_view};
    register_vfx_view::<TestCpuSystem2D, TestGpuSystem2D>(
        world,
        VfxViewDescriptor {
            camera: |_| VfxViewCamera {
                position: Vector3::ZERO.to_glam(),
                facing: Vector3::UNIT_Z.to_glam(),
                mask: u32::MAX,
                depth_view_projection: None,
            },
            uniform: |_| None,
            output_rect: |_, native, _, _| Some(native),
            emitter_position: |world, entity| {
                world
                    .get_component::<acacia_ecs::WorldTransform2D>(entity)
                    .map_or(Vector3::ZERO.to_glam(), |t| {
                        Vector3::from_xy(t.position(), 0.0).to_glam()
                    })
            },
            prepare_draw_order: |_| {},
        },
    );
}
