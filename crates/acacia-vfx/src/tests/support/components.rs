use acacia_core::AssetRef;
use acacia_loader::Handle;
use glam::{Quat, Vec3};

use crate::unstable::component_kit::{EmitterCore, ParticleEventRecords, ParticleSystemComponent};
use crate::{
    EmitParams, EmitterState, FinishedAction, ParameterOverrides, ParameterValue, Particle,
    ParticleBackend, ParticleCollisionEvent, ParticleDeathEvent, ParticleEffect, SeedMode,
    StopBehavior,
};

crate::define_particle_system! {
    TestCpuSystem, Vec3, Quat, "fixture", Cpu,
    shadow = TestCpuAuthored = "TestCpuAuthored",
    events = ParticleEventRecords, ParticleDeathEvent, ParticleCollisionEvent
}

crate::define_particle_system! {
    TestGpuSystem, Vec3, Quat, "fixture", Gpu,
    shadow = TestGpuAuthored = "TestGpuAuthored",
    events = ParticleEventRecords, ParticleDeathEvent, ParticleCollisionEvent
}

pub(crate) type TestParticle = Particle<Vec3>;
pub(crate) type TestEmitParams = EmitParams<Vec3>;

pub(crate) fn register_gpu_executor(world: &mut acacia_ecs::World) {
    crate::unstable::component_kit::register_gpu_particle_system::<TestGpuSystem>(
        world,
        |world, entity| {
            world
                .get_component::<acacia_ecs::GlobalTransform3D>(entity)
                .map_or((Vec3::ZERO, Quat::IDENTITY), |t| (t.position, t.rotation))
        },
        |_| u32::MAX,
    );
}

pub(crate) fn register_view(world: &mut acacia_ecs::World) {
    use crate::unstable::component_kit::{VfxViewCamera, VfxViewDescriptor, register_vfx_view};
    register_vfx_view::<TestCpuSystem, TestGpuSystem>(
        world,
        VfxViewDescriptor {
            camera: |_| VfxViewCamera {
                position: Vec3::ZERO,
                facing: Vec3::Z,
                mask: u32::MAX,
                depth_view_projection: None,
            },
            uniform: |_| None,
            output_rect: |_, native, _, _| Some(native),
            emitter_position: |world, entity| {
                world
                    .get_component::<acacia_ecs::GlobalTransform3D>(entity)
                    .map_or(Vec3::ZERO, |t| t.position)
            },
            prepare_draw_order: |_| {},
        },
    );
}
