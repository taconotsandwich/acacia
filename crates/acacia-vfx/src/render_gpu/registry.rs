type PlanExchange = fn(&mut World, GpuEmitterId) -> Option<&mut dyn GpuPlanExchange>;
type NodePose = fn(&World, Entity) -> (Vec3, Quat);

#[derive(Clone, Copy)]
struct GpuExecutor {
    dimension: ParticleDimension,
    collect: fn(&World, &mut CompiledEffectCache, &GpuExecutor, &mut Vec<EmitterFrame>),
    exchange: PlanExchange,
    node_pose: NodePose,
    camera_mask: fn(&World) -> u32,
}

#[derive(Default)]
struct GpuExecutorRegistry {
    entries: Vec<GpuExecutor>,
}

impl Resource for GpuExecutorRegistry {}

pub fn register_gpu_particle_system<C: ParticleSystemComponent>(
    world: &mut World,
    node_pose: NodePose,
    camera_mask: fn(&World) -> u32,
) {
    assert_eq!(C::BACKEND, crate::ParticleBackend::Gpu);
    let dimension = C::Vec::DIMENSION;
    if world.get_resource::<GpuExecutorRegistry>().is_none() {
        world.insert_resource(GpuExecutorRegistry::default());
    }
    let registry = world.resource_mut::<GpuExecutorRegistry>();
    let entry = GpuExecutor {
        dimension,
        collect: collect_dimension::<C>,
        exchange: exchange_plan::<C>,
        node_pose,
        camera_mask,
    };
    if let Some(existing) = registry.entries.iter_mut().find(|entry| entry.dimension == dimension) {
        *existing = entry;
    } else {
        registry.entries.push(entry);
    }
}

fn exchange_plan<C: ParticleSystemComponent>(
    world: &mut World,
    id: GpuEmitterId,
) -> Option<&mut dyn GpuPlanExchange> {
    world.get_component_mut::<C>(id.entity)
        .filter(|emitter| emitter.core().gpu.instance == id.instance)
        .map(|emitter| emitter as &mut dyn GpuPlanExchange)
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

fn emitter_mut(world: &mut World, id: GpuEmitterId) -> Option<&mut dyn GpuPlanExchange> {
    let exchange = world.get_resource::<GpuExecutorRegistry>()?.entries.iter()
        .find(|entry| entry.dimension == id.dimension)?.exchange;
    exchange(world, id)
}
