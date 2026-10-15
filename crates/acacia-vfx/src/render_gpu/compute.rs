// ---------------------------------------------------------------------------
// The per-frame executor: collecting emitters and preparing their slots
// ---------------------------------------------------------------------------

/// A GPU emitter: its node and the GPU system (2D or 3D) it plays. A node
/// carrying both runs one slot for each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct GpuEmitterId {
    pub entity: Entity,
    pub dimension: ParticleDimension,
    pub instance: crate::gpu::GpuInstance,
}

/// The half of an emitter component the executor writes: it takes the
/// recorded plan, hands it back, and reports alive counts.
trait GpuPlanExchange {
    fn take_plan(&mut self) -> GpuFramePlan;
    fn return_plan(&mut self, plan: GpuFramePlan);
    fn record_sample(&mut self, sample: AliveSample);
    fn record_execution(&mut self, frame: u64, steps: &[f32], child_dt: f32);
}

/// The executor's view of an emitter component, for either dimension.
trait GpuEmitterComponent: GpuPlanExchange + acacia_ecs::EnableableComponent + 'static {
    type Vec: SimVec;
    const DIMENSION: ParticleDimension;
    fn emitter_core(&self) -> &EmitterCore<Self::Vec>;
    /// Whether the emitter has anything to run this frame.
    fn on_gpu(&self) -> bool;
    fn effect_ref(&self) -> acacia_core::AssetRef<ParticleEffect>;
    fn capacity(&self, effect_max: u32) -> u32;
    /// How many times the emitter was cleared.
    fn cleared(&self) -> u32;
    fn sorting(&self) -> i32;
    /// The node's world position and rotation, in 3D.
    fn node_pose(world: &World, entity: Entity) -> (Vec3, Quat);
}

macro_rules! impl_gpu_emitter_component {
    ($name:ty, $vec:ty, $dimension:expr, $transform:ty, |$t:ident| $pose:expr) => {
        impl GpuPlanExchange for $name {
            fn take_plan(&mut self) -> GpuFramePlan {
                self.take_gpu_plan()
            }

            fn return_plan(&mut self, plan: GpuFramePlan) {
                self.return_gpu_plan(plan);
            }

            fn record_sample(&mut self, sample: AliveSample) {
                self.record_gpu_sample(sample);
            }

            fn record_execution(&mut self, frame: u64, steps: &[f32], child_dt: f32) {
                self.record_gpu_execution(frame, steps, child_dt);
            }
        }

        impl GpuEmitterComponent for $name {
            type Vec = $vec;
            const DIMENSION: ParticleDimension = $dimension;

            fn emitter_core(&self) -> &EmitterCore<$vec> {
                self.core()
            }

            fn on_gpu(&self) -> bool {
                self.state() != EmitterState::Stopped
            }

            fn effect_ref(&self) -> acacia_core::AssetRef<ParticleEffect> {
                self.effect
            }

            fn capacity(&self, effect_max: u32) -> u32 {
                self.capacity_for(effect_max)
            }

            fn cleared(&self) -> u32 {
                self.clear_generation()
            }

            fn sorting(&self) -> i32 {
                self.sorting_order
            }

            fn node_pose(world: &World, entity: Entity) -> (Vec3, Quat) {
                world
                    .get_component::<$transform>(entity)
                    .map_or((Vec3::ZERO, Quat::IDENTITY), |$t| $pose)
            }
        }
    };
}

#[cfg(feature = "particles3d")]
impl_gpu_emitter_component!(
    GpuParticleSystem3D,
    Vec3,
    ParticleDimension::D3,
    acacia_ecs::GlobalTransform3D,
    |transform| (transform.position, transform.rotation)
);

#[cfg(feature = "particles2d")]
impl_gpu_emitter_component!(
    GpuParticleSystem2D,
    glam::Vec2,
    ParticleDimension::D2,
    acacia_ecs::GlobalTransform2D,
    |transform| (
        transform.position.extend(0.0),
        Quat::from_rotation_z(transform.rotation)
    )
);

/// The component `id` names, for the plan exchange.
fn emitter_mut(world: &mut World, id: GpuEmitterId) -> Option<&mut dyn GpuPlanExchange> {
    #[cfg(feature = "particles3d")]
    if id.dimension == ParticleDimension::D3 {
        return world
            .get_component_mut::<GpuParticleSystem3D>(id.entity)
            .filter(|emitter| emitter.core().gpu.instance == id.instance)
            .map(|emitter| emitter as &mut dyn GpuPlanExchange);
    }
    #[cfg(feature = "particles2d")]
    if id.dimension == ParticleDimension::D2 {
        return world
            .get_component_mut::<GpuParticleSystem2D>(id.entity)
            .filter(|emitter| emitter.core().gpu.instance == id.instance)
            .map(|emitter| emitter as &mut dyn GpuPlanExchange);
    }
    None
}

/// One GPU emitter as this frame runs it.
struct EmitterFrame {
    id: GpuEmitterId,
    plan: GpuFramePlan,
    effect: Arc<CompiledEffect>,
    /// Each authored sub-emitter's compiled child (`None` while it loads).
    children: Vec<Option<Arc<CompiledEffect>>>,
    /// The particle cap the emitter asks for.
    requested: u32,
    clear_generation: u32,
    /// The parameters the emitter's values read this frame.
    parameters: Vec<glam::Vec4>,
    /// The transform the emitter's last step ran with, in 3D (a 2D emitter
    /// sits on the z = 0 plane and turns about +Z).
    position: Vec3,
    rotation: Quat,
    /// Whether the emitter shows this frame (active, enabled, on a layer the
    /// particle camera renders).
    drawn: bool,
    sorting_order: i32,
}

impl EmitterFrame {
    /// Whether the emitter's particles move in the z = 0 plane.
    fn planar(&self) -> bool {
        self.id.dimension == ParticleDimension::D2
    }
}

/// A camera the frame sorts and collides against.
#[derive(Clone, Copy)]
#[cfg_attr(not(feature = "particles3d"), allow(dead_code))]
struct FrameCamera {
    position: Vec3,
    view_projection: Mat4,
}

/// The camera each dimension's particles render for. 2D particles sort
/// against the 2D camera and never collide with the depth buffer, so only
/// its position matters.
#[derive(Clone, Copy, Default)]
struct FrameCameras {
    d3: Option<FrameCamera>,
    d2: Option<Vec3>,
}

impl FrameCameras {
    fn of(world: &World) -> Self {
        #[cfg(feature = "particles3d")]
        let d3 = acacia_render3d::main_camera3d(world).map(|(_, camera, transform)| FrameCamera {
            position: transform.position,
            view_projection: camera.projection_matrix() * camera.view_matrix(&transform),
        });
        #[cfg(not(feature = "particles3d"))]
        let d3 = None;
        #[cfg(feature = "particles2d")]
        let d2 = vfx_camera_position_2d(world);
        #[cfg(not(feature = "particles2d"))]
        let d2 = None;
        Self { d3, d2 }
    }

    /// The position `dimension`'s particles sort against.
    fn sort_position(&self, dimension: ParticleDimension) -> Vec3 {
        match dimension {
            ParticleDimension::D2 => self.d2,
            ParticleDimension::D3 => self.d3.map(|camera| camera.position),
        }
        .unwrap_or(Vec3::ZERO)
    }

    /// The camera `dimension`'s depth collisions read: the 3D camera, whose
    /// depth the scene wrote; none for 2D particles.
    fn depth(&self, dimension: ParticleDimension) -> Option<FrameCamera> {
        self.d3.filter(|_| dimension == ParticleDimension::D3)
    }
}

/// The texture-sheet grid of an effect's first texture-sheet op.
fn compiled_sheet_grid(effect: &CompiledEffect) -> Option<(u32, u32)> {
    effect.ops.ops.iter().find_map(|op| match &op.op {
        crate::compiled::Op::TextureSheet { grid, .. } => Some((grid.x.max(1), grid.y.max(1))),
        _ => None,
    })
}

/// `PreRender`: run every GPU emitter's frame plan on the device and publish
/// the frame's GPU draws. See the [module docs](self).
pub(crate) fn prepare_gpu_particles_system(world: &mut World) {
    let mut draws = world.remove_resource::<GpuDrawList>().unwrap_or_default();
    draws.items.clear();
    if let Some(gpu) = world.get_resource::<GpuDevice>().map(|gpu| gpu.clone()) {
        let mut frames = collect_frames(world);
        if let Some(mut state) = take_gpu_state(world, &gpu, !frames.is_empty()) {
            state.readback.off = world.get_resource::<GpuReadbackOff>().is_some();
            for (id, sample) in state.readback.drain() {
                if let Some(emitter) = emitter_mut(world, id) {
                    emitter.record_sample(sample);
                }
            }
            run_frames(world, &gpu, &mut state, &frames, &mut draws);
            world.insert_resource(state);
        }
        for frame in frames.drain(..) {
            if let Some(emitter) = emitter_mut(world, frame.id) {
                emitter.return_plan(frame.plan);
            }
        }
    }
    world.insert_resource(draws);
}

/// The executor's state, built the first frame a GPU emitter needs it.
fn take_gpu_state(world: &mut World, gpu: &GpuDevice, needed: bool) -> Option<GpuParticleState> {
    if let Some(state) = world.remove_resource::<GpuParticleState>() {
        return Some(state);
    }
    if !needed || world.get_resource::<GpuParticlesUnavailable>().is_some() {
        return None;
    }
    let shaders = world
        .get_resource::<ShaderVariantCache>()
        .map(|cache| Arc::clone(cache.library()))?;
    match GpuParticleState::new(gpu, &shaders) {
        Ok(state) => Some(state),
        Err(error) => {
            tracing::warn!(
                %error,
                "the GPU particle kernels are unavailable on this device; GPU particle emitters will not run"
            );
            world.insert_resource(GpuParticlesUnavailable);
            None
        }
    }
}

/// Every GPU system with something to run this frame, 2D and 3D, in
/// [`GpuEmitterId`] order, with the plans the simulate system recorded.
fn collect_frames(world: &mut World) -> Vec<EmitterFrame> {
    let mut cache = world
        .remove_resource::<CompiledEffectCache>()
        .unwrap_or_default();
    let mut frames = Vec::new();
    #[cfg(feature = "particles3d")]
    {
        let mask = vfx_camera_mask_3d(world);
        collect_dimension::<GpuParticleSystem3D>(world, &mut cache, mask, &mut frames);
    }
    #[cfg(feature = "particles2d")]
    {
        let mask = vfx_camera_mask_2d(world);
        collect_dimension::<GpuParticleSystem2D>(world, &mut cache, mask, &mut frames);
    }
    world.insert_resource(cache);
    frames.sort_by_key(|frame| frame.id);
    for frame in &mut frames {
        if let Some(emitter) = emitter_mut(world, frame.id) {
            frame.plan = emitter.take_plan();
        }
    }
    frames
}

/// The frames of every `C` system with something to run.
fn collect_dimension<C: GpuEmitterComponent>(
    world: &World,
    cache: &mut CompiledEffectCache,
    mask: u32,
    frames: &mut Vec<EmitterFrame>,
) {
    let emitter_tid = ComponentTypeId::of::<C>();
    let mut entities = Vec::new();
    for table in world.archetypes().tables(IncludeInactive) {
        if table.has_component(emitter_tid) {
            entities.extend(table.rows(IncludeInactive).map(|(_, entity)| entity));
        }
    }
    frames.extend(
        entities
            .into_iter()
            .filter_map(|entity| emitter_frame::<C>(world, cache, entity, mask)),
    );
}

fn emitter_frame<C: GpuEmitterComponent>(
    world: &World,
    cache: &mut CompiledEffectCache,
    entity: Entity,
    mask: u32,
) -> Option<EmitterFrame> {
    let emitter = world.get_component::<C>(entity)?;
    if !emitter.on_gpu() {
        return None;
    }
    let effect_ref = emitter.effect_ref();
    let source = try_resolve_effect_ref(world, effect_ref)?;
    let effect = cache.get(effect_ref.id(), &source);
    let children = effect
        .sub_emitters
        .iter()
        .map(|desc| {
            try_resolve_effect_ref(world, desc.effect)
                .map(|child| cache.get(desc.effect.id(), &child))
        })
        .collect();
    let core = emitter.emitter_core();
    let (position, rotation) = match core.transform {
        Some(transform) => (
            transform.position.to_vec3(),
            <C::Vec as SimVec>::rotation_quat(transform.rotation),
        ),
        None => C::node_pose(world, entity),
    };
    let parameters = if core.parameters.is_empty() {
        effect.default_parameters.clone()
    } else {
        core.parameters.clone()
    };
    let drawn = world.is_active_in_hierarchy(entity)
        && world.is_component_enabled::<C>(entity)
        && emitter_on_camera_layers(world, entity, mask);
    Some(EmitterFrame {
        id: GpuEmitterId {
            entity,
            dimension: C::DIMENSION,
            instance: core.gpu.instance,
        },
        plan: GpuFramePlan::default(),
        requested: emitter
            .capacity(effect.lifecycle.max_particles)
            .clamp(1, MAX_PARTICLE_CAPACITY),
        clear_generation: emitter.cleared(),
        parameters,
        position,
        rotation,
        drawn,
        sorting_order: emitter.sorting(),
        effect,
        children,
    })
}

/// The capacity the memory budget grants an emitter asking for `requested`
/// particles that cost `cost`, the `held` bytes it already occupies counted
/// as free. Reclaims the warm pool when that is what makes it fit; `None`
/// when not even one particle fits.
fn grant(
    state: &mut GpuParticleState,
    requested: u32,
    cost: StorageCost,
    budget_bytes: u64,
    held: u64,
) -> Option<u32> {
    let mut budget = state.budget_state(budget_bytes);
    budget.used_bytes = budget.used_bytes.saturating_sub(held);
    match decide_admission(budget, requested, cost) {
        AdmissionDecision::Admit { max_particles } => Some(max_particles),
        AdmissionDecision::ReclaimThenAdmit { max_particles }
        | AdmissionDecision::ReclaimAndReduce { max_particles } => {
            state.pool.drain_warm();
            Some(max_particles)
        }
        AdmissionDecision::Reject => None,
    }
}

/// Admit a new emitter under the memory budget: reclaim the warm pool and
/// reduce the capacity when needed, or leave it inactive (warning once).
fn admit(
    gpu: &GpuDevice,
    state: &mut GpuParticleState,
    frame: &EmitterFrame,
    budget_bytes: u64,
) -> Result<Option<GpuEmitterSlot>, GpuError> {
    let cost = storage_cost(&frame.effect, &frame.children);
    let Some(granted) = grant(state, frame.requested, cost, budget_bytes, 0) else {
        if state.rejected.insert(frame.id) {
            tracing::warn!(
                entity = ?frame.id.entity,
                budget_bytes,
                "GPU particle emitter does not fit the GPU memory budget; it stays inactive until memory frees up"
            );
        }
        return Ok(None);
    };
    if granted < frame.requested && !state.rejected.contains(&frame.id) {
        tracing::warn!(
            entity = ?frame.id.entity,
            requested = frame.requested,
            granted,
            "GPU particle emitter runs with fewer particles to fit the GPU memory budget"
        );
    }
    state.rejected.remove(&frame.id);
    let mut slot = GpuEmitterSlot::new(
        gpu,
        &mut state.pool,
        &frame.effect,
        frame.requested,
        granted,
        cost.bytes(granted),
    )?;
    slot.clear_generation = frame.clear_generation;
    Ok(Some(slot))
}

/// Match a slot's sub-emitter pools to the effect's resolved children:
/// keep the pools whose shape still fits, (re)create the others, release
/// the ones whose child went away. A child whose program does not fit the
/// kernels gets no pool.
fn sync_children(
    gpu: &GpuDevice,
    pool: &mut BufferPool,
    slot: &mut GpuEmitterSlot,
    children: &[Option<Arc<CompiledEffect>>],
    planar: bool,
) -> Result<(), GpuError> {
    let wanted = if slot.events_capacity == 0 {
        0
    } else {
        children.len()
    };
    while slot.children.len() > wanted {
        if let Some(Some(child)) = slot.children.pop() {
            child.slot.pool.release(pool);
        }
    }
    slot.children.resize_with(wanted, || None);
    for (entry, child) in slot.children.iter_mut().zip(children) {
        let keep = match (entry.as_ref(), child) {
            (Some(existing), Some(child)) => existing.slot.layout() == child_layout(child),
            _ => false,
        };
        if keep {
            continue;
        }
        if let Some(old) = entry.take() {
            old.slot.pool.release(pool);
        }
        let Some(child) = child else {
            continue;
        };
        let role = ProgramRole {
            child: true,
            planar,
        };
        let Ok(program) = GpuProgram::encode(child, &child.default_parameters, 0, role) else {
            continue;
        };
        let mut slot = PoolSlot::new(gpu, pool, child_layout(child), Arc::clone(child))?;
        slot.program.update(gpu, &program, child)?;
        *entry = Some(ChildSlot { slot });
    }
    slot.bytes = slot.main.layout().bytes()
        + events_bytes(slot.events_capacity)
        + slot
            .children
            .iter()
            .flatten()
            .map(|child| child.slot.layout().bytes())
            .sum::<u64>();
    Ok(())
}

/// Bring a sub-emitter pool's program up to date with its child effect
/// (a reloaded effect of the same shape keeps its pool).
fn refresh_child(
    gpu: &GpuDevice,
    child: &mut ChildSlot,
    effect: &Arc<CompiledEffect>,
    planar: bool,
) -> Result<bool, GpuError> {
    if Arc::ptr_eq(&child.slot.effect, effect) {
        return Ok(true);
    }
    let role = ProgramRole {
        child: true,
        planar,
    };
    let Ok(program) = GpuProgram::encode(effect, &effect.default_parameters, 0, role) else {
        return Ok(false);
    };
    child.slot.program.update(gpu, &program, effect)?;
    child.slot.effect = Arc::clone(effect);
    Ok(true)
}

/// The step uniform that empties a pool (`cs_clear`).
fn clear_step(capacity: u32, index_count: u32) -> GpuStep {
    let mut step = GpuStep {
        spawn: [capacity, 0, 0, 0],
        misc: [0, 0, 0, index_count],
        ..GpuStep::default()
    };
    step_frame(&mut step, Vec3::ZERO, Quat::IDENTITY, Vec3::ZERO);
    step
}
