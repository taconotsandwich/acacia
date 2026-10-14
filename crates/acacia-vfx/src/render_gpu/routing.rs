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
    /// back-to-front sort.
    Sorting,
}

/// Decide whether an effect must be handed to the CPU backend, and why.
///
/// Every reason is a capability the GPU path does not have yet. Rather than
/// drop the authored behavior on the floor, the caller runs the whole emitter
/// on the CPU (without rewriting its authored backend) and warns once.
fn cpu_only_reason(effect: &ParticleEffect) -> Option<CpuOnlyReason> {
    if !effect.sub_emitters.is_empty() {
        return Some(CpuOnlyReason::SubEmitters);
    }
    if matches!(
        effect.render_mode,
        RenderMode::Trail | RenderMode::Mesh | RenderMode::StretchedBillboard
    ) {
        return Some(CpuOnlyReason::RenderMode);
    }
    if effect.events.collision || effect.collision.response {
        return Some(CpuOnlyReason::Collision);
    }
    if effect.events.death {
        return Some(CpuOnlyReason::DeathEvents);
    }
    if effect
        .modifiers
        .iter()
        .any(|m| matches!(m, ModifierDesc::TextureSheetAnimation { .. }))
    {
        return Some(CpuOnlyReason::TextureSheet);
    }
    if !gpu_modifier_order_matches(&effect.modifiers) {
        return Some(CpuOnlyReason::ModifierOrder);
    }
    if effect.sorting == SortMode::PerParticle {
        return Some(CpuOnlyReason::Sorting);
    }
    None
}

/// Where a modifier sits in the GPU sim kernel's fixed order, and which slot it
/// fills. The additive velocity terms (gravity, force, velocity offset, noise)
/// commute with each other, so they share rank 0; drag, the speed limit, and
/// per-frame inherited velocity follow in that order. Modifiers that write a
/// field of their own (color, size, rotation) or act only at spawn have no
/// rank: their position in the list cannot change the result.
fn gpu_modifier_rank(modifier: &ModifierDesc) -> Option<(u8, u8)> {
    match modifier {
        ModifierDesc::Gravity { .. } => Some((0, 0)),
        ModifierDesc::ForceOverLifetime { .. } => Some((0, 1)),
        ModifierDesc::VelocityOverLifetime { .. } => Some((0, 2)),
        ModifierDesc::Noise { .. } => Some((0, 3)),
        ModifierDesc::LinearDrag { .. } => Some((1, 4)),
        ModifierDesc::LimitVelocity { .. } => Some((2, 5)),
        ModifierDesc::InheritVelocity {
            mode: InheritModeDesc::Current,
            ..
        } => Some((3, 6)),
        _ => None,
    }
}

/// Whether the GPU kernel's fixed order reproduces the authored modifier list:
/// the ranked modifiers appear in non-decreasing rank, and no single-slot kind
/// repeats (the kernel keeps one parameter set per kind, while the CPU applies
/// every entry). Per-frame inherited velocity sums on both sides, so it may
/// repeat.
fn gpu_modifier_order_matches(modifiers: &[ModifierDesc]) -> bool {
    let mut last_rank = 0u8;
    let mut seen_slots = 0u8;
    for modifier in modifiers {
        let Some((rank, slot)) = gpu_modifier_rank(modifier) else {
            continue;
        };
        if rank < last_rank {
            return false;
        }
        last_rank = rank;
        let bit = 1u8 << slot;
        if seen_slots & bit != 0 && rank != 3 {
            return false;
        }
        seen_slots |= bit;
    }
    true
}

fn warn_cpu_route(entity: Entity, effect: &ParticleEffect, reason: CpuOnlyReason) {
    match reason {
        CpuOnlyReason::SubEmitters => tracing::warn!(
            entity = ?entity,
            sub_emitters = effect.sub_emitters.len(),
            "particle effect authors sub-emitters, which only the CPU backend releases; simulating this emitter on the CPU"
        ),
        CpuOnlyReason::RenderMode => tracing::warn!(
            entity = ?entity,
            render_mode = ?effect.render_mode,
            "particle effect authors a render mode only the CPU backend draws; simulating this emitter on the CPU"
        ),
        CpuOnlyReason::Collision => tracing::warn!(
            entity = ?entity,
            events = effect.events.collision,
            response = effect.collision.response,
            "particle effect collides with the world, which only the CPU backend queries; simulating this emitter on the CPU"
        ),
        CpuOnlyReason::DeathEvents => tracing::warn!(
            entity = ?entity,
            "particle effect publishes death events, which only the CPU backend captures; simulating this emitter on the CPU"
        ),
        CpuOnlyReason::TextureSheet => tracing::warn!(
            entity = ?entity,
            "particle effect animates a texture sheet, which only the CPU backend draws; simulating this emitter on the CPU"
        ),
        CpuOnlyReason::ModifierOrder => tracing::warn!(
            entity = ?entity,
            "particle effect orders or repeats velocity modifiers in a way the GPU kernel's fixed order would change; simulating this emitter on the CPU"
        ),
        CpuOnlyReason::Sorting => tracing::warn!(
            entity = ?entity,
            "particle effect sorts particles back to front, which only the CPU backend does; simulating this emitter on the CPU"
        ),
    }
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
/// under its gravity over its longest life. Any modifier that can push a
/// particle further than that (forces, velocity offsets, noise, inherited
/// velocity) makes the bound unbounded, so such an emitter is never culled.
fn gpu_effect_bound_radius(effect: &ParticleEffect) -> f32 {
    let shape = match &effect.shape {
        EmitterShapeDesc::Sphere { radius } | EmitterShapeDesc::Hemisphere { radius } => *radius,
        EmitterShapeDesc::Cone { radius, .. } => *radius,
        EmitterShapeDesc::Box { half_extents } => half_extents.length(),
        EmitterShapeDesc::Point => 0.0,
        _ => return f32::INFINITY,
    };
    let mut gravity = 0.0f32;
    for modifier in &effect.modifiers {
        match modifier {
            ModifierDesc::Gravity { acceleration } => gravity += acceleration.length(),
            ModifierDesc::ForceOverLifetime { .. }
            | ModifierDesc::VelocityOverLifetime { .. }
            | ModifierDesc::Noise { .. }
            | ModifierDesc::InheritVelocity { .. } => return f32::INFINITY,
            _ => {}
        }
    }
    let speed = effect.speed_range.0.abs().max(effect.speed_range.1.abs());
    let life = effect.lifetime_range.0.max(effect.lifetime_range.1).max(0.0);
    let radius = shape.abs() + speed * life + 0.5 * gravity * life * life;
    if radius.is_finite() {
        radius
    } else {
        f32::INFINITY
    }
}
