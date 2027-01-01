use acacia_core::{Entity, Quaternion, Resource, Vector3};
use acacia_ecs::world::World;

use crate::compiled::CompiledEffectCache;
use crate::emitter::ParticleBackend;
use crate::emitter::runtime::{ParticleSystemComponent, ParticleSystemExt};
use crate::events::ParticleDimension;
#[cfg(not(target_arch = "wasm32"))]
use crate::gpu::AliveSample;
use crate::gpu::GpuFramePlan;
use crate::space::SimVec;

use super::compute::{EmitterFrame, GpuEmitterId, GpuPlanExchange, collect_dimension};
use super::cpu::{CpuStaging, collect_cpu_dimension};

type PlanExchange = fn(&mut World, GpuEmitterId) -> Option<&mut dyn GpuPlanExchange>;
type NodePose = fn(&World, Entity) -> (Vector3, Quaternion);

#[derive(Clone, Copy)]
pub(super) struct GpuExecutor {
    pub(super) dimension: ParticleDimension,
    pub(super) collect: fn(&World, &mut CompiledEffectCache, &GpuExecutor, &mut Vec<EmitterFrame>),
    pub(super) collect_cpu: fn(&World, &mut CompiledEffectCache, &GpuExecutor, &mut CpuStaging),
    exchange: PlanExchange,
    pub(super) node_pose: NodePose,
    pub(super) camera_mask: fn(&World) -> u32,
}

#[derive(Default)]
pub(super) struct GpuExecutorRegistry {
    pub(super) entries: Vec<GpuExecutor>,
}

impl Resource for GpuExecutorRegistry {}

pub fn register_gpu_particle_system<Cpu: ParticleSystemComponent, Gpu: ParticleSystemComponent<Vec = Cpu::Vec>>(
    world: &mut World,
    node_pose: NodePose,
    camera_mask: fn(&World) -> u32,
) {
    assert_eq!(Cpu::BACKEND, ParticleBackend::Cpu);
    assert_eq!(Gpu::BACKEND, ParticleBackend::Gpu);
    let dimension = Gpu::Vec::DIMENSION;
    if world.get_resource::<GpuExecutorRegistry>().is_none() {
        world.insert_resource(GpuExecutorRegistry::default());
    }
    let mut registry = world.resource_mut::<GpuExecutorRegistry>();
    let entry = GpuExecutor {
        dimension,
        collect: collect_dimension::<Gpu>,
        collect_cpu: collect_cpu_dimension::<Cpu>,
        exchange: exchange_plan::<Gpu>,
        node_pose,
        camera_mask,
    };
    if let Some(existing) = registry.entries.iter_mut().find(|entry| entry.dimension == dimension) {
        *existing = entry;
    } else {
        registry.entries.push(entry);
    }
}

/// Whether [`register_gpu_particle_system`] has registered `Cpu`/`Gpu` in
/// `world`.
pub fn is_gpu_particle_system_registered<Cpu: ParticleSystemComponent, Gpu: ParticleSystemComponent<Vec = Cpu::Vec>>(
    world: &World,
) -> bool {
    world.get_resource::<GpuExecutorRegistry>().is_some_and(|registry| {
        registry
            .entries
            .iter()
            .any(|entry| entry.dimension == Gpu::Vec::DIMENSION)
    })
}

fn exchange_plan<C: ParticleSystemComponent>(world: &mut World, id: GpuEmitterId) -> Option<&mut dyn GpuPlanExchange> {
    world
        .get_component_mut::<C>(id.entity)
        .filter(|emitter| emitter.core().gpu.instance == id.instance)
        .map(|emitter| emitter.into_inner() as &mut dyn GpuPlanExchange)
}

impl<C: ParticleSystemComponent> GpuPlanExchange for C {
    fn take_plan(&mut self) -> GpuFramePlan {
        self.take_gpu_plan()
    }

    fn return_plan(&mut self, plan: GpuFramePlan) {
        self.return_gpu_plan(plan);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn record_sample(&mut self, sample: AliveSample) {
        self.record_gpu_sample(sample);
    }

    fn record_execution(&mut self, frame: u64, steps: &[f32], child_dt: f32) {
        self.record_gpu_execution(frame, steps, child_dt);
    }
}

pub(super) fn emitter_mut(world: &mut World, id: GpuEmitterId) -> Option<&mut dyn GpuPlanExchange> {
    let exchange = world
        .get_resource::<GpuExecutorRegistry>()?
        .entries
        .iter()
        .find(|entry| entry.dimension == id.dimension)?
        .exchange;
    exchange(world, id)
}
