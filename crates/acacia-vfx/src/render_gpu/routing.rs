// ---------------------------------------------------------------------------
// Interim CPU routing and GPU slot lifecycle
// ---------------------------------------------------------------------------

/// Why an authored effect cannot be simulated by the GPU backend yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CpuOnlyReason {
    /// Releasing a sub-emitter needs the parent particle's position at its
    /// birth/death/collision — CPU-side state the GPU sim only has in device
    /// memory, so honoring it here would mean a per-frame readback.
    SubEmitters,
    /// The GPU draw is a plain vertex-pull billboard: a ribbon needs each
    /// particle's recent positions, an instanced mesh needs the authored
    /// mesh's geometry, and a stretched billboard needs the velocity stretch,
    /// none of which this path builds.
    RenderMode,
    /// The swept collision query runs against the physics world through a
    /// [`CollisionProvider`](crate::events::CollisionProvider), which the GPU
    /// sim has no way to call from a compute kernel — so neither collision
    /// events nor the contact response would ever fire there.
    Collision,
    /// Death events are captured on the CPU as particles die; the GPU kills
    /// particles in device memory and reports nothing back.
    DeathEvents,
    /// The GPU billboard samples the whole texture; it has no sprite-sheet
    /// frame selection.
    TextureSheet,
    /// The GPU kernel applies velocity modifiers in a fixed order with one slot
    /// per kind; this effect authors an order (or a repeat) that order would
    /// change.
    ModifierOrder,
    /// The GPU draw issues particles in slot order; it has no per-particle
    /// sort by distance or age.
    Sorting,
    /// The GPU billboard pipeline only alpha-blends.
    Blend,
    /// The GPU kernels simulate in world space only.
    LocalSpace,
    /// The GPU path has no prewarm pass.
    Prewarm,
    /// The GPU spawn kernel samples the plain shape only: no arc, emit-from
    /// mode, offset, rotation, scale or direction blending.
    ShapeOptions,
    /// A value the GPU kernels cannot evaluate: a start value other than a
    /// constant (or a uniform range for speed and lifetime), angular velocity,
    /// a per-particle random or bound op value, or a curve where the kernel
    /// reads a constant.
    Values,
}

/// Decide whether an effect must be handed to the CPU backend, and why.
///
/// Every reason is a capability the GPU path does not have yet. Rather than
/// drop the authored behavior on the floor, the caller runs the whole emitter
/// on the CPU (without rewriting its authored backend) and warns once.
fn cpu_only_reason(effect: &CompiledEffect) -> Option<CpuOnlyReason> {
    if !effect.sub_emitters.is_empty() {
        return Some(CpuOnlyReason::SubEmitters);
    }
    if matches!(
        effect.render.mode,
        RenderMode::Trail | RenderMode::Mesh | RenderMode::StretchedBillboard
    ) {
        return Some(CpuOnlyReason::RenderMode);
    }
    if effect.collision.mode == CollisionMode::World
        && (effect.events.collision || effect.collision.response)
    {
        return Some(CpuOnlyReason::Collision);
    }
    if effect.events.death {
        return Some(CpuOnlyReason::DeathEvents);
    }
    if effect.ops.any(|op| matches!(op, Op::TextureSheet { .. })) {
        return Some(CpuOnlyReason::TextureSheet);
    }
    if !gpu_op_order_matches(&effect.ops.ops) {
        return Some(CpuOnlyReason::ModifierOrder);
    }
    if effect.render.sort != SortMode::None {
        return Some(CpuOnlyReason::Sorting);
    }
    if effect.render.blend != BlendMode::Alpha {
        return Some(CpuOnlyReason::Blend);
    }
    if effect.lifecycle.local {
        return Some(CpuOnlyReason::LocalSpace);
    }
    if effect.lifecycle.prewarm {
        return Some(CpuOnlyReason::Prewarm);
    }
    if !effect.shape.is_plain() {
        return Some(CpuOnlyReason::ShapeOptions);
    }
    if !gpu_values_supported(effect) {
        return Some(CpuOnlyReason::Values);
    }
    None
}

/// Where an op sits in the GPU sim kernel's fixed order, and which slot it
/// fills.
///
/// The velocity terms that only add (gravity, force, noise) commute, so they
/// share rank 0; drag and the speed limit follow in that order. Offsets
/// (velocity over lifetime, current inherited velocity) never touch the stored
/// velocity, and visual ops rebuild from the start values, so neither has a
/// rank: their position in the list cannot change the result.
fn gpu_op_slot(op: &Op) -> Option<(Option<u8>, u16)> {
    let (rank, slot) = match op {
        Op::Gravity { .. } => (Some(0), 0),
        Op::Force { .. } => (Some(0), 1),
        Op::Noise { .. } => (Some(0), 2),
        Op::Drag { .. } => (Some(1), 3),
        Op::LimitVelocity { .. } => (Some(2), 4),
        Op::VelocityOffset { .. } => (None, 5),
        Op::Color { .. } => (None, 6),
        Op::Size { .. } => (None, 7),
        Op::Rotation { .. } => (None, 8),
        Op::InheritCurrent { .. } | Op::TextureSheet { .. } => return None,
    };
    Some((rank, 1 << slot))
}

/// Whether the GPU kernel's fixed order reproduces the authored op list: the
/// ranked ops appear in non-decreasing rank, and no single-slot kind repeats
/// (the kernel keeps one parameter set or table per kind, while the CPU runs
/// every entry). Current inherited velocity sums on both sides, so it may
/// repeat.
fn gpu_op_order_matches(ops: &[CompiledOp]) -> bool {
    let mut last_rank = 0u8;
    let mut seen = 0u16;
    for op in ops {
        let Some((rank, bit)) = gpu_op_slot(&op.op) else {
            continue;
        };
        if let Some(rank) = rank {
            if rank < last_rank {
                return false;
            }
            last_rank = rank;
        }
        if seen & bit != 0 {
            return false;
        }
        seen |= bit;
    }
    true
}

/// Whether the interim GPU kernels can evaluate every value of `effect`.
fn gpu_values_supported(effect: &CompiledEffect) -> bool {
    let uniform = |value: &CompiledValue<f32>| {
        matches!(
            value,
            CompiledValue::Constant(_) | CompiledValue::Range { .. }
        )
    };
    let initial = &effect.initial;
    if !uniform(&initial.speed)
        || !uniform(&initial.lifetime)
        || initial.size.as_constant().is_none()
        || initial.rotation.as_constant().is_none()
        || initial.color.as_constant().is_none()
        || initial.angular_velocity.as_constant() != Some(0.0)
    {
        return false;
    }
    if effect
        .ops
        .inherit_initial
        .iter()
        .any(|(factor, _)| factor.as_constant().is_none())
    {
        return false;
    }
    fn baked<T>(value: &CompiledValue<T>) -> bool {
        matches!(
            value,
            CompiledValue::Constant(_) | CompiledValue::Curve { .. }
        )
    }
    effect.ops.ops.iter().all(|op| match &op.op {
        Op::Gravity { acceleration } => acceleration.as_constant().is_some(),
        Op::Noise { amplitude, .. } => amplitude.as_constant().is_some(),
        Op::Drag { drag } => drag.as_constant().is_some(),
        Op::LimitVelocity { max_speed, .. } => max_speed.as_constant().is_some(),
        Op::InheritCurrent { factor } => factor.as_constant().is_some(),
        Op::Force { force, .. } => baked(force),
        Op::VelocityOffset { velocity, .. } => baked(velocity),
        Op::Size { size } => baked(size),
        Op::Rotation { rotation } => baked(rotation),
        Op::Color { color } => {
            matches!(
                color,
                CompiledColor::Constant(_) | CompiledColor::Gradient { .. }
            )
        }
        Op::TextureSheet { .. } => true,
    })
}

fn warn_cpu_route(entity: Entity, effect: &CompiledEffect, reason: CpuOnlyReason) {
    let detail = match reason {
        CpuOnlyReason::SubEmitters => "authors sub-emitters, which only the CPU backend releases",
        CpuOnlyReason::RenderMode => "authors a render mode only the CPU backend draws",
        CpuOnlyReason::Collision => "collides with the world, which only the CPU backend queries",
        CpuOnlyReason::DeathEvents => "publishes death events, which only the CPU backend captures",
        CpuOnlyReason::TextureSheet => "animates a texture sheet, which only the CPU backend draws",
        CpuOnlyReason::ModifierOrder => {
            "orders or repeats modifiers in a way the GPU kernel's fixed order would change"
        }
        CpuOnlyReason::Sorting => "sorts its particles, which only the CPU backend does",
        CpuOnlyReason::Blend => "blends other than Alpha, which only the CPU backend draws",
        CpuOnlyReason::LocalSpace => "simulates in local space, which only the CPU backend does",
        CpuOnlyReason::Prewarm => "prewarms, which only the CPU backend does",
        CpuOnlyReason::ShapeOptions => "authors shape options only the CPU backend samples",
        CpuOnlyReason::Values => "authors values only the CPU backend evaluates",
    };
    tracing::warn!(
        entity = ?entity,
        render_mode = ?effect.render.mode,
        "particle effect {detail}; simulating this emitter on the CPU"
    );
}

/// Run the given emitters on the CPU from now on, once the device borrow is
/// gone.
///
/// These emitters were never spawn-stepped, so their `pending_emit` /
/// `elapsed` are intact and the CPU simulate path resumes them losslessly next
/// frame. The authored `backend` is left as written: only the runtime route
/// changes, so saving the world or reading the field from a script still shows
/// what the author chose.
fn apply_cpu_fallbacks(world: &mut World, entities: Vec<Entity>) {
    for entity in entities {
        if let Some(emitter) = world.get_component_mut::<ParticleSystem3D>(entity) {
            emitter.route_to_cpu();
        }
    }
}

/// What the slot reconcile should do with one emitter's GPU buffers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SlotAction {
    /// Still a GPU emitter with current particles: leave the buffers alone.
    Keep,
    /// Still a GPU emitter, but cleared since the buffers were last used
    /// (`clear`, `stop`, `restart`): kill every device particle.
    Reset,
    /// No longer a playing GPU emitter (despawned, component removed, stopped,
    /// or now on the CPU): return the buffers to the pool.
    Release,
}

/// Decide what to do with the GPU buffers an emitter holds.
///
/// A disabled or hierarchy-inactive emitter keeps its buffers, frozen, the way
/// a disabled CPU emitter keeps its particle buffer: it is neither dispatched
/// nor drawn until it is enabled again.
fn slot_action(emitter: Option<&ParticleSystem3D>, buffers_generation: u32) -> SlotAction {
    let Some(emitter) = emitter else {
        return SlotAction::Release;
    };
    if emitter.effective_backend() != ParticleBackend::Gpu
        || emitter.state() == EmitterState::Stopped
    {
        return SlotAction::Release;
    }
    if emitter.clear_generation() != buffers_generation {
        return SlotAction::Reset;
    }
    SlotAction::Keep
}

/// Bring the GPU slot table in line with the emitters as they stand this
/// frame: release the buffers of every emitter that stopped running on the
/// GPU, and reset the device particles of every emitter cleared since its
/// buffers were last used.
fn reconcile_gpu_slots(world: &World, state: &mut GpuParticleState, gpu: &GpuDevice) {
    let tracked: Vec<(Entity, u32)> = state
        .iter_emitters()
        .map(|(entity, buffers)| (entity, buffers.clear_generation))
        .collect();
    for (entity, generation) in tracked {
        let emitter = world.get_component::<ParticleSystem3D>(entity);
        match slot_action(emitter.as_deref(), generation) {
            SlotAction::Keep => {}
            SlotAction::Release => {
                state.release_emitter(entity);
            }
            SlotAction::Reset => {
                let Some(current) = emitter.map(|emitter| emitter.clear_generation()) else {
                    continue;
                };
                let Some(buffers) = state.emitter_buffers_mut(entity) else {
                    continue;
                };
                match buffers.reset(gpu) {
                    Ok(()) => buffers.clear_generation = current,
                    Err(error) => {
                        tracing::warn!(%error, entity = ?entity, "failed to reset GPU particles");
                        state.release_emitter(entity);
                    }
                }
            }
        }
    }
}

/// A conservative radius around the emitter that every particle of `effect`
/// stays within, for frustum culling a GPU emitter whose particle positions
/// live in device memory.
///
/// The shape extent plus the farthest a particle can travel at its top speed
/// under its gravity over its longest life. Any op that can push a particle
/// further than that (forces, velocity offsets, noise, inherited velocity)
/// makes the bound unbounded, so such an emitter is never culled.
fn gpu_effect_bound_radius(effect: &CompiledEffect) -> f32 {
    let Some(shape) = effect.shape.extent() else {
        return f32::INFINITY;
    };
    if !effect.ops.inherit_initial.is_empty() {
        return f32::INFINITY;
    }
    let mut gravity = 0.0f32;
    for op in &effect.ops.ops {
        match &op.op {
            Op::Gravity { acceleration } => match acceleration.as_constant() {
                Some(acceleration) => gravity += acceleration.length(),
                None => return f32::INFINITY,
            },
            Op::Force { .. }
            | Op::VelocityOffset { .. }
            | Op::Noise { .. }
            | Op::InheritCurrent { .. } => return f32::INFINITY,
            _ => {}
        }
    }
    let (Some(speed), Some(life)) = (
        effect.initial.speed.max_abs(&effect.luts),
        effect.max_lifetime,
    ) else {
        return f32::INFINITY;
    };
    let radius = shape.abs() + speed * life + 0.5 * gravity * life * life;
    if radius.is_finite() {
        radius
    } else {
        f32::INFINITY
    }
}
