//! The CPU particle simulation step and its ECS systems.
//!
//! [`simulate_emitter`] is the dimension-generic core: for one `Playing`,
//! CPU-backed emitter it sizes the buffer, advances time, spawns, ages, runs
//! modifiers, integrates motion, and kills expired particles — in the canonical
//! order taken from the GPU `cs_main` compute kernel (particle spec §10):
//!
//! ```text
//! age += dt;
//! <modifiers in author order>
//! pos += vel * dt;
//! ```
//!
//! with spawn happening before the age/modifier/integrate pass (so new
//! particles start at `age = 0`) and kill happening after it.
//!
//! Two thin ECS systems — [`particle_simulate_3d`] and [`particle_simulate_2d`]
//! — resolve each emitter's [`ParticleEffect`] through the [`AssetServer`],
//! read its world transform, and forward to the per-emitter `simulate_step`
//! method (which owns the private runtime fields). 3D and 2D emitters live in
//! disjoint archetypes, so the two systems never alias.
//!
//! ## On `Assets<ParticleEffect>`
//!
//! The engine has no generic `Assets<T>` resource; runtime asset data is reached
//! through [`AssetServer`] + [`Handle<T>`]. These systems therefore take
//! `Res<AssetServer>`, look up the emitter's effect id via `get_handle` /
//! `load`, and read the loaded [`ParticleEffect`] from the handle. Emitters
//! whose effect is not yet loaded are skipped this frame.

use std::sync::Arc;

use acacia_app::Time;
use acacia_core::AssetId;
#[cfg(feature = "particles2d")]
use acacia_ecs::GlobalTransform2D;
use acacia_ecs::{Active, EventWriter, GlobalTransform3D, Query, Res, ResMut};
use acacia_loader::{AssetServer, HandleState};
#[cfg(all(feature = "particles2d", feature = "physics-2d"))]
use acacia_physics2d::{
    PhysicsQuery2D, PhysicsWorld2D, PhysicsWorlds2D, QueryTriggerMode2D, World2DId,
};
#[cfg(feature = "physics-3d")]
use acacia_physics3d::queries::{PhysicsQueryFilter3D, QueryTriggerMode3D};
#[cfg(feature = "physics-3d")]
use acacia_physics3d::PhysicsWorld3D;
use glam::{Vec2, Vec3};

use crate::budget::{should_simulate_while_culled, VfxBudget};
use crate::buffer::{ParticleBuffer, ParticleVec};
use crate::curve::Lerp;
use crate::effect::ParticleEffect;
#[cfg(feature = "particles2d")]
use crate::emitter::ParticleEmitter2D;
use crate::emitter::{EmitterState, ParticleBackend, ParticleEmitter};
use crate::events::{CollisionProvider, ParticleCollisionEvent, ParticleDeathEvent};
use crate::kill::{kill_expired, kill_expired_with_events};
use crate::lod::lod_spawn_scale;
use crate::modifier::{Modifier, ModifierContext};
use crate::rng::Rng;
use crate::spawn::{spawn_bursts, spawn_pending, spawn_rate, SpawnParams, SpawnTransform};

/// Upper bound (seconds) on a single simulation step's delta time.
///
/// `Time::delta_secs()` is not upper-bounded, so a hitch, breakpoint, or a
/// paused-then-resumed window can hand the sim one enormous `dt`. Feeding that
/// straight in would age and teleport every particle by a full frame's worth of
/// motion at once. We clamp to 1 s — the same cap the previous prototype
/// (`ParticleSystem::update`) used — which keeps a recovered hitch to at most
/// one second of catch-up rather than an unbounded jump.
///
/// `pub(crate)` so the GPU spawn path (`ParticleEmitter::gpu_spawn_step`) applies
/// the same finite-check + clamp + skip-on-`dt<=0` guard, keeping the GPU spawn
/// timeline identical to the CPU one (and making the first dt==0 frame a no-op so
/// a `time:0` burst fires exactly once).
pub(crate) const MAX_DELTA_SECS: f32 = 1.0;

/// All the runtime state a single emitter needs simulated for one step.
///
/// Grouping the `&mut` runtime fields into one struct keeps
/// [`simulate_emitter`]'s signature manageable and lets the per-emitter
/// `simulate_step` method hand its private fields over by reference.
pub struct SimulateState<'a, V: ParticleVec + Lerp> {
    /// Live particle storage (sized lazily on first run).
    pub particles: &'a mut ParticleBuffer<V>,
    /// Fractional spawn-rate accumulator, carried across steps.
    pub accumulator: &'a mut f32,
    /// Seconds the emitter has been playing (advanced by `dt` here).
    pub elapsed: &'a mut f32,
    /// Script-queued spawn count, drained to zero here.
    pub pending_emit: &'a mut u32,
    /// Emitter world position at the end of the previous step; updated here.
    pub last_world_pos: &'a mut Option<V>,
    /// Drain target for [`ParticleDeathEvent`]s captured this step.
    ///
    /// `Some` only when the effect's [`EventConfig::death`](crate::events::EventConfig::death)
    /// is set; the ECS system then forwards these into an
    /// [`EventWriter`](acacia_ecs::EventWriter). `None` (the common case) keeps
    /// the allocation-free kill path.
    pub death_events: Option<&'a mut Vec<ParticleDeathEvent>>,
    /// Drain target for [`ParticleCollisionEvent`]s captured this step.
    ///
    /// `Some` only when the effect's
    /// [`EventConfig::collision`](crate::events::EventConfig::collision) is set
    /// and the ECS system supplied a provider. `None` keeps the integration
    /// loop free of collision raycasts.
    pub collision_events: Option<&'a mut Vec<ParticleCollisionEvent>>,
}

/// Per-emitter immutable inputs for one simulate step.
pub struct EmitterInputs<'a, V: ParticleVec + Lerp, S, R>
where
    S: FnMut(&mut Rng) -> (V, V),
    R: Fn(V) -> V,
{
    /// The resolved effect asset (spawn rate, ranges, bursts).
    pub effect: &'a ParticleEffect,
    /// The emitter's runtime modifier list for this dimension.
    pub modifiers: &'a [Modifier<V>],
    /// Shape sampler producing `(local_pos, dir)` pairs.
    pub sample: S,
    /// Rotate a local vector into world space (identity if no rotation).
    pub rotate: R,
    /// Per-emitter cap on simultaneously live particles.
    pub max_particles: u32,
    /// Simulation backend; `Gpu` short-circuits the CPU path.
    pub backend: ParticleBackend,
    /// Current playback state; only `Playing` simulates.
    pub state: EmitterState,
    /// Deterministic RNG seed.
    pub seed: u64,
    /// Emitter world position this frame.
    pub world_pos: V,
    /// Distance from the camera to the emitter, if known. Drives distance LOD
    /// when the effect has an [`lod`](ParticleEffect::lod) config; `None` means
    /// "no camera info" and is treated as full LOD (scale `1.0`).
    pub distance: Option<f32>,
    /// Whether the emitter is inside the view frustum this frame. Combined with
    /// the effect's [`culling`](ParticleEffect::culling) config to decide
    /// whether to advance simulation while off-screen. Defaults to `true` until
    /// a frustum-culling unit supplies real visibility (see module docs).
    pub visible: bool,
    /// Frame-scoped global particle budget, if present. When `Some`, spawns are
    /// clamped so the combined live count across emitters never exceeds the
    /// budget; existing particles are never killed to make room.
    pub budget: Option<&'a mut VfxBudget>,
    /// Per-particle swept collision query provider, used only when the effect
    /// opts into collision events.
    pub collision_provider: Option<&'a dyn CollisionProvider>,
}

#[cfg(feature = "physics-3d")]
struct PhysicsCollisionProvider3D<'a> {
    world: &'a PhysicsWorld3D,
}

#[cfg(feature = "physics-3d")]
impl CollisionProvider for PhysicsCollisionProvider3D<'_> {
    fn raycast(&self, prev: Vec3, curr: Vec3, layers: u32) -> Option<ParticleCollisionEvent> {
        let delta = curr - prev;
        let max_distance = delta.length();
        if max_distance <= 1.0e-6 || !max_distance.is_finite() {
            return None;
        }
        let hit = self.world.raycast_query(
            prev,
            delta,
            max_distance,
            PhysicsQueryFilter3D {
                layer_mask: layers,
                trigger_mode: QueryTriggerMode3D::Collide,
                hit_backfaces: false,
                ignore_entity: None,
            },
        )?;
        Some(ParticleCollisionEvent {
            position: hit.point,
            normal: hit.normal,
            collided: Some(hit.entity),
        })
    }
}

#[cfg(all(feature = "particles2d", feature = "physics-2d"))]
struct PhysicsCollisionProvider2D<'a> {
    world: &'a PhysicsWorld2D,
}

#[cfg(all(feature = "particles2d", feature = "physics-2d"))]
impl CollisionProvider for PhysicsCollisionProvider2D<'_> {
    fn raycast(&self, prev: Vec3, curr: Vec3, layers: u32) -> Option<ParticleCollisionEvent> {
        let origin = prev.truncate();
        let delta = curr.truncate() - origin;
        let max_distance = delta.length();
        if max_distance <= 1.0e-6 || !max_distance.is_finite() {
            return None;
        }
        let hit = self.world.raycast(
            origin,
            delta / max_distance,
            max_distance,
            PhysicsQuery2D {
                layers: Some(layers),
                trigger_mode: QueryTriggerMode2D::Collide,
                ignore: None,
            },
        )?;
        Some(ParticleCollisionEvent {
            position: hit.point.extend(0.0),
            normal: hit.normal.extend(0.0),
            collided: Some(hit.entity),
        })
    }
}

/// Advance one emitter by `dt`, returning early for non-simulating emitters.
///
/// Steps (matching the module-level ordering):
/// 1. Skip unless `Playing` on the `Cpu` backend, and (when culled) unless the
///    effect's culling config keeps simulating off-screen.
/// 2. Ensure buffer capacity == `max_particles` (lazy first-run sizing).
/// 3. Advance `elapsed` and derive this frame's emitter velocity from the
///    world-position delta (`(pos - last_pos) / dt`), then record `last_pos`.
/// 4. Spawn: continuous rate (fractional accumulator) + scheduled bursts +
///    drained pending emits, scaled by distance LOD and clamped to the global
///    particle budget.
/// 5. `age += dt` for all live particles.
/// 6. Apply each modifier in author order.
/// 7. `pos += vel * dt`.
/// 8. Kill expired particles (capturing death events when enabled).
pub fn simulate_emitter<V, S, R>(
    state: SimulateState<'_, V>,
    mut inputs: EmitterInputs<'_, V, S, R>,
    dt: f32,
) where
    V: ParticleVec + Lerp,
    S: FnMut(&mut Rng) -> (V, V),
    R: Fn(V) -> V,
{
    // 1. Only CPU-backed, Playing emitters simulate here. The GPU backend is a
    //    later unit; Paused/Stopped emitters retain their buffers untouched.
    //    Frustum-culled emitters also skip the step when the effect opts out of
    //    off-screen simulation (`simulate_off_screen = false`): elapsed is
    //    frozen and the buffer is left as-is until the emitter re-enters view.
    let frozen_by_culling = !should_simulate_while_culled(inputs.visible, &inputs.effect.culling);
    if inputs.backend == ParticleBackend::Gpu
        || inputs.state != EmitterState::Playing
        || frozen_by_culling
    {
        // Keep last_world_pos current so velocity doesn't spike when the
        // emitter resumes after a pause/teleport/cull.
        *state.last_world_pos = Some(inputs.world_pos);
        return;
    }

    // Sanitize the delta time before it drives any of the sim arithmetic
    // (`elapsed += dt`, emitter velocity `1/dt`, `age += dt`, `pos += vel*dt`).
    // `Time::delta_secs()` is neither finite-guaranteed nor upper-bounded, so a
    // non-finite delta would smear NaN through every particle and one huge
    // delta after a hitch would age/teleport them all at once. Drop non-finite
    // deltas to 0 and clamp the rest to `[0, MAX_DELTA_SECS]`; then skip the
    // whole step when nothing advances. This mirrors the previous prototype's
    // `dt = if delta.is_finite() { delta.clamp(0.0, 1.0) } else { 0.0 }` plus
    // its `dt <= 0.0` early return. Bug-1's t=0-burst start is keyed off the
    // (still-empty) buffer at the time origin, not off this step running, so
    // skipping zero/negative deltas here never suppresses the first burst: the
    // first delta that actually advances is still recognized as the start.
    let dt = if dt.is_finite() {
        dt.clamp(0.0, MAX_DELTA_SECS)
    } else {
        0.0
    };
    if dt <= 0.0 {
        // No time passes: keep last_world_pos current (no velocity spike on the
        // next real step) and leave the buffer/elapsed untouched.
        *state.last_world_pos = Some(inputs.world_pos);
        return;
    }

    // 2. Lazily size the buffer to max_particles. Only grows while empty so no
    //    live particle is ever discarded; a zero cap leaves it untouched.
    if inputs.max_particles > 0
        && state.particles.is_empty()
        && state.particles.capacity() < inputs.max_particles
    {
        *state.particles = ParticleBuffer::with_capacity(inputs.max_particles);
    }

    // 3. Advance time and derive emitter velocity from the world-pos delta.
    let elapsed_prev = *state.elapsed;
    // Whether this is the emitter's very first simulate step of its current
    // playback epoch — the one (and only one) step on which bursts scheduled at
    // `time == 0` must fire, by including the spawn window's lower bound so
    // `(0, dt]` becomes `[0, dt]`.
    //
    // This must be a *persistent property of the runtime state*, not
    // `elapsed_prev == 0.0` alone: the engine delivers `dt == 0.0` on the first
    // frame (`Time::delta_secs` starts at 0), so `elapsed` stays 0 across the
    // first two steps. Keying solely off `elapsed_prev == 0.0` would mark *both*
    // of those steps as the start and fire a one-shot `time: 0` burst twice
    // (2N particles). We instead derive "at the emission start" from state that
    // a real first step mutates: the buffer is still empty and we are at the
    // time origin. After the start step spawns the burst, the buffer is no
    // longer empty, so a following zero-dt step is correctly *not* treated as a
    // second start. Because `restart()`/`clear()` empty the buffer and reset
    // `elapsed` to 0, a restarted emitter re-fires its `time: 0` burst exactly
    // once, as intended.
    let at_emission_start = elapsed_prev == 0.0 && state.particles.is_empty();
    *state.elapsed += dt;
    let elapsed_now = *state.elapsed;
    let include_burst_start = at_emission_start;

    let world_vel = match (*state.last_world_pos, dt > 0.0) {
        (Some(last), true) => (inputs.world_pos + last * -1.0) * (1.0 / dt),
        // First frame (no history) or a zero dt: no measurable velocity.
        _ => V::zero(),
    };
    *state.last_world_pos = Some(inputs.world_pos);

    let mut rng = Rng::new(inputs.seed.wrapping_add(elapsed_to_stream(elapsed_prev)));

    let transform = SpawnTransform {
        world_pos: inputs.world_pos,
        world_vel,
        rotate: &inputs.rotate,
    };

    // 4. Spawn from all three sources. The sampler is borrowed per call.
    //
    // Distance LOD scales the continuous spawn rate before the accumulator, so
    // a Reduced-band emitter spawns `factor`x as many over time (bursts and
    // scripted emits keep their authored counts). With no LOD config or no
    // camera distance, the scale is 1.0.
    let lod_scale = match (&inputs.effect.lod, inputs.distance) {
        (Some(lod), Some(distance)) => lod_spawn_scale(distance, lod),
        _ => 1.0,
    };
    let effective_spawn_rate = inputs.effect.spawn_rate * lod_scale;

    // Global budget: clamp the effective cap so new spawns cannot push the
    // combined live count past the budget. The frame headroom
    // (`frame_remaining`) already has *every* simulatable emitter's existing
    // particles subtracted (done once, before any emitter spawns, by
    // `vfx_budget_begin_frame`), so spawns reserved here are the only thing that
    // can consume it — existing particles are never killed to make room. With no
    // budget resource, the per-emitter `max_particles` is the only cap.
    let live_now = state.particles.count();
    let effective_max = match inputs.budget.as_deref_mut() {
        Some(budget) => {
            let spawn_room = budget.frame_remaining();
            inputs
                .max_particles
                .min(live_now.saturating_add(spawn_room))
        }
        None => inputs.max_particles,
    };

    {
        let mut params = SpawnParams {
            speed_range: inputs.effect.speed_range,
            lifetime_range: inputs.effect.lifetime_range,
            sample: &mut inputs.sample,
            modifiers: inputs.modifiers,
        };
        spawn_rate(
            state.particles,
            state.accumulator,
            effective_spawn_rate,
            effective_max,
            dt,
            &mut params,
            &transform,
            &mut rng,
        );
    }
    {
        let mut params = SpawnParams {
            speed_range: inputs.effect.speed_range,
            lifetime_range: inputs.effect.lifetime_range,
            sample: &mut inputs.sample,
            modifiers: inputs.modifiers,
        };
        spawn_bursts(
            state.particles,
            &inputs.effect.bursts,
            effective_max,
            elapsed_prev,
            elapsed_now,
            include_burst_start,
            &mut params,
            &transform,
            &mut rng,
        );
    }
    if *state.pending_emit > 0 {
        let mut params = SpawnParams {
            speed_range: inputs.effect.speed_range,
            lifetime_range: inputs.effect.lifetime_range,
            sample: &mut inputs.sample,
            modifiers: inputs.modifiers,
        };
        spawn_pending(
            state.particles,
            *state.pending_emit,
            effective_max,
            &mut params,
            &transform,
            &mut rng,
        );
        *state.pending_emit = 0;
    }

    // Reserve the particles we actually added from the global budget so later
    // emitters in this frame see the reduced headroom. (Existing particles were
    // already accounted above.)
    if let Some(budget) = inputs.budget.as_deref_mut() {
        let added = state.particles.count().saturating_sub(live_now);
        budget.reserve(added);
    }

    // 5. Age every live particle.
    for age in state.particles.ages_mut() {
        *age += dt;
    }

    // 6. Apply modifiers in author order.
    let ctx = ModifierContext {
        delta_time: dt,
        elapsed: elapsed_now,
        emitter_position: inputs.world_pos,
        emitter_velocity: world_vel,
    };
    for modifier in inputs.modifiers {
        modifier.apply(state.particles, &ctx);
    }

    // 7. Integrate position with the post-modifier velocity (semi-implicit
    //    Euler, matching the modifier crate's gravity test expectations).
    //    When collision events are enabled, raycast the swept segment from the
    //    previous to current particle position and record hits.
    let count = state.particles.count() as usize;
    let mut collision_events = state.collision_events;
    let collision_provider = if inputs.effect.events.collision {
        inputs.collision_provider
    } else {
        None
    };
    for i in 0..count {
        let v = state.particles.velocities()[i];
        let prev = state.particles.positions()[i];
        let curr = prev + v * dt;
        state.particles.positions_mut()[i] = curr;
        if let (Some(provider), Some(out)) = (collision_provider, collision_events.as_deref_mut()) {
            if let Some(event) = provider.raycast(
                prev.to_vec3(),
                curr.to_vec3(),
                inputs.effect.events.collision_layers,
            ) {
                out.push(event);
            }
        }
    }

    // 8. Kill expired particles. When death events are enabled, capture each
    //    dying particle's final state before the swap-remove; otherwise use the
    //    allocation-free fast path.
    match state.death_events {
        Some(out) => {
            kill_expired_with_events(state.particles, out);
        }
        None => {
            kill_expired(state.particles);
        }
    }
}

/// Fold an `elapsed` time into an RNG stream offset.
///
/// Spawning re-seeds each step from `seed + f(elapsed_prev)` so a given seed +
/// timeline replays identically while successive frames still draw distinct
/// values. The mapping quantizes `elapsed` to a stable integer so it is robust
/// against tiny float jitter.
///
/// Resolution is **microseconds**, not milliseconds. Quantizing to whole
/// milliseconds collapsed every step within the same millisecond onto one
/// stream id, so two consecutive steps with a sub-millisecond delta (high frame
/// rates, or several sub-steps within a frame) re-seeded the identical RNG
/// stream and produced correlated spawn positions, directions, speeds, and
/// lifetimes (visible clumping). A microsecond resolution gives distinct stream
/// ids whenever `elapsed` differs by >= 1 microsecond while staying fully
/// deterministic — the same `elapsed` sequence always maps to the same ids, so
/// a fixed seed + fixed step/dt sequence still replays bit-for-bit.
///
/// `pub(crate)` so the GPU spawn path (`gpu::SimParams::from_effect`) folds the
/// *same* per-step offset into its spawn seed, keeping the CPU and GPU spawn RNG
/// decorrelated across frames in lockstep (a `time:0` burst handed to either
/// backend draws from the same stream id for `elapsed_prev`).
pub(crate) fn elapsed_to_stream(elapsed: f32) -> u64 {
    // Microseconds, clamped to non-negative, as a stable per-step stream id.
    (elapsed.max(0.0) * 1_000_000.0) as u64
}

// ---------------------------------------------------------------------------
// Per-dimension shape samplers (used by the emitter `simulate_step` method)
// ---------------------------------------------------------------------------

/// Build a `(local_pos, dir)` sampler for a concrete 3D shape.
///
/// `mesh` supplies the precomputed [`MeshSampleData`](crate::shape::MeshSampleData)
/// for an [`EmitterShape3D::MeshSurface`](crate::shape::EmitterShape3D::MeshSurface)
/// emitter — resolved + cached from the [`AssetServer`] by
/// [`particle_simulate_3d`] (the GPU prepare path resolves it the same way). When
/// the mesh is `None` (a non-mesh shape, or a mesh that has not finished loading),
/// `MeshSurface` falls back to point behavior (origin + random unit-sphere
/// direction), exactly like the GPU's `mesh_triangle_count == 0` path. The closure
/// borrows the mesh data, which outlives the single `simulate_emitter` call it is
/// consumed in, so it still has no borrow tie to the emitter itself.
pub fn sample_shape_3d<'m>(
    shape: crate::shape::EmitterShape3D,
    mesh: Option<&'m crate::shape::MeshSampleData>,
) -> impl FnMut(&mut Rng) -> (Vec3, Vec3) + 'm {
    move |rng| shape.sample(rng, mesh)
}

/// Build a `(local_pos, dir)` sampler for a concrete 2D shape.
///
/// 2D shapes have no mesh-surface variant, so the `mesh` argument (kept for a
/// uniform sampler signature across dimensions in the emitter macro) is ignored.
pub fn sample_shape_2d<'m>(
    shape: crate::shape::EmitterShape2D,
    _mesh: Option<&'m crate::shape::MeshSampleData>,
) -> impl FnMut(&mut Rng) -> (Vec2, Vec2) + 'm {
    move |rng| shape.sample(rng)
}

// ---------------------------------------------------------------------------
// Asset resolution
// ---------------------------------------------------------------------------

/// Resolve a [`ParticleEffect`] by id through the [`AssetServer`].
///
/// Returns the loaded asset, or `None` when the id is nil / unknown / still
/// loading. Mirrors the resolve helpers in `acacia-animation`: prefer an
/// existing handle, otherwise kick off a load (so a freshly-referenced effect
/// starts loading and resolves on a later frame).
fn resolve_effect(server: &AssetServer, id: AssetId) -> Option<Arc<ParticleEffect>> {
    if id == AssetId::NIL {
        return None;
    }
    if let Some(handle) = server.get_handle::<ParticleEffect>(id) {
        return handle.get();
    }
    if server.has_catalog_entry(id) {
        let handle = server.load::<ParticleEffect>(id);
        if handle.state() == HandleState::Loaded {
            return handle.get();
        }
    }
    None
}

// ---------------------------------------------------------------------------
// ECS systems
// ---------------------------------------------------------------------------

/// `Update`-phase system: reset the global particle budget for the new frame
/// and account every emitter's existing live particles against it.
///
/// Runs before the 3D/2D simulate systems (ordered in [`VfxPlugin`]). Resetting
/// to the full [`VfxBudget::global_particle_budget`] and then subtracting *all*
/// emitters' current live counts up front is what makes the global cap correct:
/// by the time any emitter spawns, `frame_remaining` already reflects every
/// existing particle, so a later emitter's large population can never be
/// "spent" by an earlier emitter's spawns. Existing particles are never killed;
/// only the leftover headroom is available for new spawns. No-op when no budget
/// resource is registered.
///
/// Only emitters that the simulate systems will actually step (those with a
/// matching transform) are accounted, so the accounting set matches the spawn
/// set exactly.
///
/// [`VfxPlugin`]: crate::plugin::VfxPlugin
#[cfg(feature = "particles2d")]
pub fn vfx_budget_begin_frame(
    budget: Option<ResMut<'_, VfxBudget>>,
    emitters_3d: Query<'_, (&'static ParticleEmitter, &'static GlobalTransform3D), Active>,
    emitters_2d: Query<'_, (&'static ParticleEmitter2D, &'static GlobalTransform2D), Active>,
) {
    let Some(mut budget) = budget else {
        return;
    };
    budget.begin_frame();
    for (emitter, _) in emitters_3d.iter() {
        budget.account(emitter.particle_count());
    }
    for (emitter, _) in emitters_2d.iter() {
        budget.account(emitter.particle_count());
    }
}

#[cfg(not(feature = "particles2d"))]
pub fn vfx_budget_begin_frame(
    budget: Option<ResMut<'_, VfxBudget>>,
    emitters_3d: Query<'_, (&'static ParticleEmitter, &'static GlobalTransform3D), Active>,
) {
    let Some(mut budget) = budget else {
        return;
    };
    budget.begin_frame();
    for (emitter, _) in emitters_3d.iter() {
        budget.account(emitter.particle_count());
    }
}

// ---------------------------------------------------------------------------
// Frustum culling: see module docs. The vfx crate does not depend on
// `acacia-render`, so the `VisibilityBitset` test against each emitter's
// bounding sphere is not wired here. The *decision* logic lives in
// `budget::should_simulate_while_culled` and is applied inside
// `simulate_emitter`; until a render-integration unit supplies real visibility,
// the systems below pass `visible = true` (emitters always simulate and the LOD
// `far` band is the only distance-based cull).
//
// TODO(render-integration): take `Res<VisibilityBitset>` here, compute each
// emitter's bounding sphere (center = world_pos, radius = max particle
// distance), and pass the tested visibility into `simulate_step_with`.
// ---------------------------------------------------------------------------

/// `Update`-phase system: simulate every 3D CPU particle emitter.
///
/// Reads `Res<Time>` for the frame delta and `Res<AssetServer>` to resolve each
/// emitter's [`ParticleEffect`]; reads `&GlobalTransform3D` for the emitter world
/// position (and rotation, applied to spawned particles). Threads the shared
/// [`VfxBudget`] through each emitter so spawns are globally clamped, and
/// forwards captured [`ParticleDeathEvent`]s to the `EventWriter`. Emitters with
/// an unloaded effect are skipped.
///
/// For a [`MeshSurface`](crate::shape::EmitterShape3D::MeshSurface) emitter it
/// resolves the referenced mesh through the [`AssetServer`] and builds (once per
/// unique mesh, cached in [`MeshSampleDataCache`]) the surface-sampling data, then
/// feeds it into the spawn so the emitter spawns ON the mesh surface — the CPU
/// analogue of the GPU prepare path's `resolve_mesh_sample_data` + per-mesh
/// triangle-buffer cache. While the mesh is still loading the data is `None` and
/// the emitter takes the Point fallback, matching the GPU's no-triangles path.
pub fn particle_simulate_3d(
    mut emitters: Query<'_, (&'static mut ParticleEmitter, &'static GlobalTransform3D), Active>,
    time: Option<Res<'_, Time>>,
    server: Option<Res<'_, AssetServer>>,
    #[cfg(feature = "physics-3d")] physics: Option<Res<'_, PhysicsWorld3D>>,
    mut budget: Option<ResMut<'_, VfxBudget>>,
    mut mesh_cache: ResMut<'_, crate::shape::MeshSampleDataCache>,
    mut death_writer: EventWriter<'_, ParticleDeathEvent>,
    mut collision_writer: EventWriter<'_, ParticleCollisionEvent>,
) {
    let dt = time.map_or(0.0, |time| time.delta_secs());
    let Some(server) = server else {
        return;
    };
    #[cfg(feature = "physics-3d")]
    let collision_provider = physics
        .as_ref()
        .map(|world| PhysicsCollisionProvider3D { world: &**world });
    #[cfg(feature = "physics-3d")]
    let collision_provider = collision_provider
        .as_ref()
        .map(|provider| provider as &dyn CollisionProvider);
    // Without the physics-3d gate there is no 3D collision backend; particles
    // simulate with collision disabled.
    #[cfg(not(feature = "physics-3d"))]
    let collision_provider: Option<&dyn CollisionProvider> = None;
    for (emitter, transform) in emitters.iter_mut() {
        let Some(effect) = resolve_effect(&server, emitter.effect.id()) else {
            continue;
        };
        let rotation = transform.rotation;
        // Resolve + cache the mesh-surface sampling data for a MeshSurface
        // emitter (a no-op `None` for every analytic/point shape). Built once per
        // unique mesh id and reused every frame; `None` while the mesh is still
        // loading, so the shape sampler takes the Point fallback until then
        // (CPU/GPU `MeshSurface`-without-data parity).
        let mesh_data = match &effect.shape {
            crate::effect::EmitterShapeDesc::MeshSurface { mesh } => {
                mesh_cache.get_or_build(&server, mesh.id())
            }
            _ => None,
        };
        // Visibility/distance wiring is a render-integration TODO (see above):
        // always visible, no LOD distance, for now.
        emitter.simulate_step_with_collision(
            &effect,
            dt,
            transform.position,
            move |v: Vec3| rotation * v,
            None,
            true,
            budget.as_deref_mut(),
            mesh_data,
            collision_provider,
        );
        if effect.events.death {
            for event in emitter.drain_death_events() {
                death_writer.send(event);
            }
        }
        if effect.events.collision {
            for event in emitter.drain_collision_events() {
                collision_writer.send(event);
            }
        }
    }
}

/// `Update`-phase system: simulate every 2D CPU particle emitter.
///
/// The 2D analogue of [`particle_simulate_3d`], reading `&GlobalTransform2D`
/// for the emitter world position and (scalar) rotation. Spawned particle
/// directions are rotated by that angle in the XY plane.
#[cfg(feature = "particles2d")]
pub fn particle_simulate_2d(
    mut emitters: Query<'_, (&'static mut ParticleEmitter2D, &'static GlobalTransform2D), Active>,
    time: Option<Res<'_, Time>>,
    server: Option<Res<'_, AssetServer>>,
    #[cfg(feature = "physics-2d")] physics: Option<Res<'_, PhysicsWorlds2D>>,
    mut budget: Option<ResMut<'_, VfxBudget>>,
    mut death_writer: EventWriter<'_, ParticleDeathEvent>,
    mut collision_writer: EventWriter<'_, ParticleCollisionEvent>,
) {
    let dt = time.map_or(0.0, |time| time.delta_secs());
    let Some(server) = server else {
        return;
    };
    #[cfg(feature = "physics-2d")]
    let collision_world = physics.as_ref().and_then(|worlds| worlds.get(World2DId(0)));
    #[cfg(feature = "physics-2d")]
    let collision_provider = collision_world.map(|world| PhysicsCollisionProvider2D { world });
    #[cfg(feature = "physics-2d")]
    let collision_provider = collision_provider
        .as_ref()
        .map(|provider| provider as &dyn CollisionProvider);
    // Without the physics-2d gate there is no 2D collision backend; particles
    // simulate with collision disabled.
    #[cfg(not(feature = "physics-2d"))]
    let collision_provider: Option<&dyn CollisionProvider> = None;
    for (emitter, transform) in emitters.iter_mut() {
        let Some(effect) = resolve_effect(&server, emitter.effect.id()) else {
            continue;
        };
        let (sin, cos) = transform.rotation.sin_cos();
        emitter.simulate_step_with_collision(
            &effect,
            dt,
            transform.position,
            move |v: Vec2| Vec2::new(v.x * cos - v.y * sin, v.x * sin + v.y * cos),
            None,
            true,
            budget.as_deref_mut(),
            // 2D emitters have no mesh-surface shape, so no mesh data is needed.
            None,
            collision_provider,
        );
        if effect.events.death {
            for event in emitter.drain_death_events() {
                death_writer.send(event);
            }
        }
        if effect.events.collision {
            for event in emitter.drain_collision_events() {
                collision_writer.send(event);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effect::{Burst, EmitterShapeDesc, ModifierDesc};
    use crate::emitter::ParticleEmitter;
    use acacia_core::{AssetId, Entity};
    use acacia_loader::Handle;

    /// Step the helper directly via the emitter's `simulate_step` (no World).
    fn step_3d(emitter: &mut ParticleEmitter, effect: &ParticleEffect, dt: f32, pos: Vec3) {
        emitter.simulate_step(effect, dt, pos, |v| v);
    }

    fn point_effect(spawn_rate: f32, lifetime: f32) -> ParticleEffect {
        ParticleEffect {
            spawn_rate,
            speed_range: (0.0, 0.0),
            lifetime_range: (lifetime, lifetime),
            max_particles: 1000,
            shape: EmitterShapeDesc::Point,
            ..Default::default()
        }
    }

    #[test]
    fn simulate_spawns_at_rate() {
        // rate 100, dt 0.01 over 100 steps => 100 spawns; long lifetime so none
        // die. (Hand-checked: 1 spawn per step.)
        let mut emitter = ParticleEmitter::new(Handle::new(AssetId::new()));
        emitter.max_particles = 1000;
        let effect = point_effect(100.0, 1000.0);
        for _ in 0..100 {
            step_3d(&mut emitter, &effect, 0.01, Vec3::ZERO);
        }
        assert_eq!(emitter.particle_count(), 100);
    }

    #[test]
    fn age_kill_invariant_holds_after_step() {
        // Mixed lifetimes; after a step every live particle has age < lifetime.
        let mut emitter = ParticleEmitter::new(Handle::new(AssetId::new()));
        emitter.max_particles = 1000;
        let mut effect = point_effect(500.0, 0.05);
        effect.lifetime_range = (0.02, 0.1);
        for _ in 0..20 {
            step_3d(&mut emitter, &effect, 0.016, Vec3::ZERO);
            let buf = emitter.particles();
            for i in 0..buf.count() as usize {
                assert!(
                    buf.ages()[i] < buf.lifetimes()[i],
                    "live particle past its lifetime: age {} >= lifetime {}",
                    buf.ages()[i],
                    buf.lifetimes()[i]
                );
            }
        }
    }

    #[test]
    fn zero_lifetime_keeps_count_zero() {
        // lifetime_range [0,0]: spawned then immediately killed each frame.
        let mut emitter = ParticleEmitter::new(Handle::new(AssetId::new()));
        emitter.max_particles = 1000;
        let effect = point_effect(100.0, 0.0);
        for _ in 0..50 {
            step_3d(&mut emitter, &effect, 0.01, Vec3::ZERO);
            assert_eq!(emitter.particle_count(), 0);
        }
    }

    #[test]
    fn capacity_does_not_overflow_and_keeps_running() {
        // rate far exceeds capacity; count saturates at max_particles, no panic.
        let mut emitter = ParticleEmitter::new(Handle::new(AssetId::new()));
        emitter.max_particles = 10;
        let effect = point_effect(100000.0, 1000.0);
        for _ in 0..5 {
            step_3d(&mut emitter, &effect, 0.1, Vec3::ZERO);
        }
        assert_eq!(emitter.particle_count(), 10);
        assert!(emitter.particles().is_full());
    }

    #[test]
    fn burst_spawns_exactly_count_on_crossing() {
        // count 50, time 0, cycles 0: exactly 50 on the frame crossing t=0,
        // none after. spawn_rate is 0 so only the burst contributes.
        let mut emitter = ParticleEmitter::new(Handle::new(AssetId::new()));
        emitter.max_particles = 1000;
        let mut effect = point_effect(0.0, 1000.0);
        effect.bursts = vec![Burst {
            time: 0.0,
            count: 50,
            cycles: 0,
            interval: 0.0,
        }];
        // The emitter starts at elapsed 0, so the first step's window is
        // [0, dt] (include_start) and the time=0 burst fires exactly once.
        step_3d(&mut emitter, &effect, 0.016, Vec3::ZERO);
        assert_eq!(emitter.particle_count(), 50);
        // No re-fire on subsequent steps (later windows are half-open).
        step_3d(&mut emitter, &effect, 0.016, Vec3::ZERO);
        step_3d(&mut emitter, &effect, 0.016, Vec3::ZERO);
        assert_eq!(emitter.particle_count(), 50);
    }

    #[test]
    fn zero_dt_first_frame_fires_time_zero_burst_once() {
        // Regression: the engine delivers dt == 0 on the very first frame
        // (Time::delta_secs starts at 0), so `elapsed` stays 0 across the first
        // two steps. A one-shot `time: 0` burst must still fire exactly N total
        // (not 2N): once on the zero-dt step, and never again on the next step.
        const N: u32 = 50;
        let mut emitter = ParticleEmitter::new(Handle::new(AssetId::new()));
        emitter.max_particles = 1000;
        let mut effect = point_effect(0.0, 1000.0); // no continuous rate
        effect.bursts = vec![Burst {
            time: 0.0,
            count: N,
            cycles: 0,
            interval: 0.0,
        }];

        // First frame: dt == 0 (the real first-frame delta). The burst fires.
        step_3d(&mut emitter, &effect, 0.0, Vec3::ZERO);
        // Second frame: dt > 0 but elapsed is still 0 going in. The old
        // `include_burst_start = elapsed_prev == 0.0` logic re-fired here for a
        // total of 2N; with the persistent emission-start signal it must not.
        step_3d(&mut emitter, &effect, 0.016, Vec3::ZERO);
        assert_eq!(emitter.particle_count(), N, "time:0 burst double-fired");

        // And it stays put on further steps.
        step_3d(&mut emitter, &effect, 0.016, Vec3::ZERO);
        assert_eq!(emitter.particle_count(), N);
    }

    #[test]
    fn normal_first_frame_fires_time_zero_burst_once() {
        // The normal case (first frame already has dt > 0) still fires the
        // time:0 burst exactly once.
        const N: u32 = 25;
        let mut emitter = ParticleEmitter::new(Handle::new(AssetId::new()));
        emitter.max_particles = 1000;
        let mut effect = point_effect(0.0, 1000.0);
        effect.bursts = vec![Burst {
            time: 0.0,
            count: N,
            cycles: 0,
            interval: 0.0,
        }];
        step_3d(&mut emitter, &effect, 0.016, Vec3::ZERO);
        assert_eq!(emitter.particle_count(), N);
        step_3d(&mut emitter, &effect, 0.016, Vec3::ZERO);
        assert_eq!(emitter.particle_count(), N);
    }

    /// Inject a single particle by hand (no spawn) with a known velocity and a
    /// long lifetime, matching the gravity test's setup.
    fn emitter_with_one_particle(velocity: Vec3) -> ParticleEmitter {
        let mut emitter = ParticleEmitter::new(Handle::new(AssetId::new()));
        emitter.max_particles = 1;
        *emitter.particles_mut() = ParticleBuffer::with_capacity(1);
        emitter.particles_mut().push(Vec3::ZERO, velocity, 1.0e9);
        emitter
    }

    #[test]
    fn huge_dt_is_clamped_to_max_step() {
        // A single enormous delta after a hitch must not teleport the particle a
        // full 1000 s of motion. With velocity (1,0,0) the displacement is
        // clamped to velocity * MAX_DELTA_SECS, not velocity * 1000.
        let effect = point_effect(0.0, 1.0e9); // no spawning
        let mut emitter = emitter_with_one_particle(Vec3::new(1.0, 0.0, 0.0));
        step_3d(&mut emitter, &effect, 1000.0, Vec3::ZERO);
        let pos = emitter.particles().positions()[0];
        assert_eq!(
            pos,
            Vec3::new(MAX_DELTA_SECS, 0.0, 0.0),
            "huge dt was not clamped (would be ~1000 unclamped)"
        );
        // Age advanced by the clamped amount too (so a long-lived particle
        // survives rather than being aged out by a 1000 s jump).
        assert!((emitter.particles().ages()[0] - MAX_DELTA_SECS).abs() < 1e-6);
    }

    #[test]
    fn non_finite_dt_produces_no_nan_and_does_not_integrate() {
        // A non-finite delta (NaN / +inf) must be rejected: no particle state
        // turns into NaN, the pre-existing particle does not move, and the step
        // spawns nothing (it is skipped entirely).
        let mut effect = point_effect(1000.0, 1.0e9); // would spawn if it ran
        effect.bursts = vec![Burst {
            time: 0.0,
            count: 10,
            cycles: 0,
            interval: 0.0,
        }];
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut emitter = emitter_with_one_particle(Vec3::new(2.0, -3.0, 4.0));
            step_3d(&mut emitter, &effect, bad, Vec3::ZERO);
            // No spawns / no integration: the single injected particle is all
            // that remains, unmoved.
            assert_eq!(
                emitter.particle_count(),
                1,
                "non-finite dt spawned/killed (dt = {bad})"
            );
            let pos = emitter.particles().positions()[0];
            let vel = emitter.particles().velocities()[0];
            assert!(
                pos.is_finite(),
                "position became non-finite (dt = {bad}): {pos:?}"
            );
            assert!(
                vel.is_finite(),
                "velocity became non-finite (dt = {bad}): {vel:?}"
            );
            assert_eq!(pos, Vec3::ZERO, "particle moved on a non-finite dt ({bad})");
            // elapsed is untouched by the skipped step.
            assert_eq!(emitter.elapsed(), 0.0);
        }
    }

    #[test]
    fn pending_emit_is_drained_on_next_step() {
        let mut emitter = ParticleEmitter::new(Handle::new(AssetId::new()));
        emitter.max_particles = 1000;
        let effect = point_effect(0.0, 1000.0);
        emitter.emit(7);
        assert_eq!(emitter.pending_emit(), 7);
        step_3d(&mut emitter, &effect, 0.016, Vec3::ZERO);
        assert_eq!(emitter.particle_count(), 7);
        assert_eq!(emitter.pending_emit(), 0);
    }

    #[test]
    fn gpu_backend_skips_simulation() {
        let mut emitter = ParticleEmitter::new(Handle::new(AssetId::new()));
        emitter.max_particles = 1000;
        emitter.backend = ParticleBackend::Gpu;
        let effect = point_effect(100.0, 1000.0);
        for _ in 0..10 {
            step_3d(&mut emitter, &effect, 0.1, Vec3::ZERO);
        }
        assert_eq!(emitter.particle_count(), 0);
    }

    #[test]
    fn paused_emitter_does_not_spawn() {
        let mut emitter = ParticleEmitter::new(Handle::new(AssetId::new()));
        emitter.max_particles = 1000;
        emitter.pause();
        let effect = point_effect(100.0, 1000.0);
        for _ in 0..10 {
            step_3d(&mut emitter, &effect, 0.1, Vec3::ZERO);
        }
        assert_eq!(emitter.particle_count(), 0);
    }

    #[test]
    fn gravity_integration_matches_semi_implicit_euler() {
        // One particle (no spawn), gravity (0,-9.81,0), stepped N times.
        // Semi-implicit Euler overshoots analytic free-fall by 0.5*g*dt*t; the
        // modifier crate documents this. Assert pos.y within that tolerance.
        let dt = 1.0 / 60.0;
        let steps = 120;
        let g = -9.81_f32;

        let mut emitter = ParticleEmitter::new(Handle::new(AssetId::new()));
        emitter.max_particles = 1;
        // No continuous spawn or bursts; inject one particle by hand. The
        // default buffer has zero capacity, so size it to 1 first (matching
        // what the lazy first-run sizing would do) before pushing — otherwise
        // the push is a no-op and the lazy resize would replace the buffer.
        *emitter.particles_mut() = ParticleBuffer::with_capacity(1);
        emitter.particles_mut().push(Vec3::ZERO, Vec3::ZERO, 1000.0);

        let effect = ParticleEffect {
            spawn_rate: 0.0,
            speed_range: (0.0, 0.0),
            lifetime_range: (1000.0, 1000.0),
            max_particles: 1,
            shape: EmitterShapeDesc::Point,
            modifiers: vec![ModifierDesc::Gravity {
                acceleration: Vec3::new(0.0, g, 0.0),
            }],
            ..Default::default()
        };

        for _ in 0..steps {
            step_3d(&mut emitter, &effect, dt, Vec3::ZERO);
        }

        let t = steps as f32 * dt;
        let py = emitter.particles().positions()[0].y;
        let vy = emitter.particles().velocities()[0].y;
        // Velocity is exact under Euler for constant acceleration.
        assert!(
            (vy - g * t).abs() < 1e-3,
            "vy = {vy}, expected ~= {}",
            g * t
        );
        // Position sits between analytic and (analytic - bias), bias = 0.5|g|dt*t.
        let analytic = 0.5 * g * t * t;
        let bias = 0.5 * (-g) * dt * t;
        assert!(
            py <= analytic + 1e-2 && py >= analytic - bias - 1e-2,
            "py = {py}, analytic = {analytic}, bias = {bias}"
        );
    }

    // -----------------------------------------------------------------------
    // LOD
    // -----------------------------------------------------------------------

    #[test]
    fn lod_reduced_band_halves_spawn_count() {
        // Same effect + interval; one emitter at full LOD (near band), one in the
        // reduced band (factor 0.5). The reduced emitter spawns ~half as many.
        let lod = crate::lod::LodConfig {
            near: 20.0,
            far: 50.0,
            factor: 0.5,
        };
        let mut effect = point_effect(100.0, 1000.0);
        effect.lod = Some(lod);

        let mut full = ParticleEmitter::new(Handle::new(AssetId::new()));
        full.max_particles = 10_000;
        let mut reduced = ParticleEmitter::new(Handle::new(AssetId::new()));
        reduced.max_particles = 10_000;

        for _ in 0..100 {
            // distance 10 => Full (scale 1.0); distance 35 => Reduced (0.5).
            full.simulate_step_with(
                &effect,
                0.01,
                Vec3::ZERO,
                |v| v,
                Some(10.0),
                true,
                None,
                None,
            );
            reduced.simulate_step_with(
                &effect,
                0.01,
                Vec3::ZERO,
                |v| v,
                Some(35.0),
                true,
                None,
                None,
            );
        }
        // Full = 100, Reduced ~= 50 (accumulator may carry a sub-1 fraction).
        assert_eq!(full.particle_count(), 100);
        assert_eq!(reduced.particle_count(), 50);
    }

    #[test]
    fn lod_culled_band_spawns_nothing() {
        let lod = crate::lod::LodConfig {
            near: 20.0,
            far: 50.0,
            factor: 0.5,
        };
        let mut effect = point_effect(100.0, 1000.0);
        effect.lod = Some(lod);
        let mut emitter = ParticleEmitter::new(Handle::new(AssetId::new()));
        emitter.max_particles = 1000;
        for _ in 0..50 {
            // distance 100 => beyond far => scale 0.0.
            emitter.simulate_step_with(
                &effect,
                0.01,
                Vec3::ZERO,
                |v| v,
                Some(100.0),
                true,
                None,
                None,
            );
        }
        assert_eq!(emitter.particle_count(), 0);
    }

    #[test]
    fn lod_absent_distance_uses_full_rate() {
        // An effect with LOD but no camera distance falls back to full rate.
        let mut effect = point_effect(100.0, 1000.0);
        effect.lod = Some(crate::lod::LodConfig::default());
        let mut emitter = ParticleEmitter::new(Handle::new(AssetId::new()));
        emitter.max_particles = 1000;
        for _ in 0..100 {
            emitter.simulate_step_with(&effect, 0.01, Vec3::ZERO, |v| v, None, true, None, None);
        }
        assert_eq!(emitter.particle_count(), 100);
    }

    // -----------------------------------------------------------------------
    // Global budget
    // -----------------------------------------------------------------------

    /// Mirror the `vfx_budget_begin_frame` system: reset the budget and account
    /// every emitter's existing live count before any of them spawn.
    fn budget_begin_frame_3d(budget: &mut crate::budget::VfxBudget, emitters: &[&ParticleEmitter]) {
        budget.begin_frame();
        for e in emitters {
            budget.account(e.particle_count());
        }
    }

    #[test]
    fn global_budget_caps_combined_live_count() {
        // Two emitters each demand 100/frame * many frames, but the shared budget
        // caps the combined live total at 120. Neither loses existing particles.
        let effect = point_effect(100.0, 1000.0);
        let mut a = ParticleEmitter::new(Handle::new(AssetId::new()));
        a.max_particles = 1000;
        let mut b = ParticleEmitter::new(Handle::new(AssetId::new()));
        b.max_particles = 1000;

        let mut budget = crate::budget::VfxBudget::with_global_budget(120);

        let mut max_combined = 0;
        for _ in 0..10 {
            // Pre-account both emitters' existing particles (as the ECS
            // begin-frame system does) before either spawns.
            budget_begin_frame_3d(&mut budget, &[&a, &b]);
            a.simulate_step_with(
                &effect,
                0.1,
                Vec3::ZERO,
                |v| v,
                None,
                true,
                Some(&mut budget),
                None,
            );
            b.simulate_step_with(
                &effect,
                0.1,
                Vec3::ZERO,
                |v| v,
                None,
                true,
                Some(&mut budget),
                None,
            );
            let combined = a.particle_count() + b.particle_count();
            max_combined = max_combined.max(combined);
            // Invariant every frame: combined live never exceeds the budget.
            assert!(combined <= 120, "combined {combined} exceeded budget 120");
        }
        // The budget is actually reached (not just trivially under).
        assert_eq!(max_combined, 120);
    }

    #[test]
    fn global_budget_never_kills_existing_particles() {
        // Fill emitter A to 100 with a generous budget, then run a frame whose
        // budget is smaller than A's live count: A keeps all 100, and B (sharing
        // the now-tight budget) spawns nothing.
        let effect = point_effect(100.0, 1000.0);
        let mut a = ParticleEmitter::new(Handle::new(AssetId::new()));
        a.max_particles = 1000;
        let mut b = ParticleEmitter::new(Handle::new(AssetId::new()));
        b.max_particles = 1000;

        let mut budget = crate::budget::VfxBudget::with_global_budget(100);
        // 10/frame (rate 100 * dt 0.1); 12 frames saturates A at the budget 100.
        for _ in 0..12 {
            budget_begin_frame_3d(&mut budget, &[&a, &b]);
            a.simulate_step_with(
                &effect,
                0.1,
                Vec3::ZERO,
                |v| v,
                None,
                true,
                Some(&mut budget),
                None,
            );
        }
        assert_eq!(a.particle_count(), 100);

        // Now the budget (80) is smaller than A's live count (100).
        let mut tight = crate::budget::VfxBudget::with_global_budget(80);
        budget_begin_frame_3d(&mut tight, &[&a, &b]);
        a.simulate_step_with(
            &effect,
            0.1,
            Vec3::ZERO,
            |v| v,
            None,
            true,
            Some(&mut tight),
            None,
        );
        b.simulate_step_with(
            &effect,
            0.1,
            Vec3::ZERO,
            |v| v,
            None,
            true,
            Some(&mut tight),
            None,
        );
        // A is never trimmed; B is throttled to zero (remaining headroom is 0).
        assert_eq!(a.particle_count(), 100);
        assert_eq!(b.particle_count(), 0);
    }

    // -----------------------------------------------------------------------
    // Death events
    // -----------------------------------------------------------------------

    #[test]
    fn death_events_emitted_one_per_killed_particle() {
        // Burst 10 particles with a short lifetime; once they age out, one death
        // event per particle is captured with the particle's last position.
        let mut effect = point_effect(0.0, 0.05);
        effect.events.death = true;
        effect.bursts = vec![Burst {
            time: 0.0,
            count: 10,
            cycles: 0,
            interval: 0.0,
        }];

        let mut emitter = ParticleEmitter::new(Handle::new(AssetId::new()));
        emitter.max_particles = 100;

        // Frame 1: burst spawns 10 (none die yet at age 0 < 0.05).
        emitter.simulate_step_with(
            &effect,
            0.01,
            Vec3::new(1.0, 2.0, 3.0),
            |v| v,
            None,
            true,
            None,
            None,
        );
        assert_eq!(emitter.particle_count(), 10);
        assert!(emitter.death_events().is_empty());

        // Step until all 10 have aged past their lifetime, collecting events.
        let mut total = 0;
        for _ in 0..20 {
            emitter.simulate_step_with(
                &effect,
                0.02,
                Vec3::new(1.0, 2.0, 3.0),
                |v| v,
                None,
                true,
                None,
                None,
            );
            let drained = emitter.take_death_events();
            for e in &drained {
                // Point shape, zero speed => particle never moves from the
                // emitter world position.
                assert_eq!(e.position, Vec3::new(1.0, 2.0, 3.0));
                assert_eq!(e.lifetime, 0.05);
            }
            total += drained.len();
        }
        assert_eq!(total, 10);
        assert_eq!(emitter.particle_count(), 0);
    }

    #[test]
    fn death_events_not_captured_when_disabled() {
        // Default effect (events.death = false): the fast kill path runs and no
        // events accumulate even as particles die.
        let mut effect = point_effect(0.0, 0.05);
        effect.bursts = vec![Burst {
            time: 0.0,
            count: 5,
            cycles: 0,
            interval: 0.0,
        }];
        assert!(!effect.events.death);
        let mut emitter = ParticleEmitter::new(Handle::new(AssetId::new()));
        emitter.max_particles = 100;
        for _ in 0..20 {
            step_3d(&mut emitter, &effect, 0.02, Vec3::ZERO);
            assert!(emitter.death_events().is_empty());
        }
        assert_eq!(emitter.particle_count(), 0);
    }

    // -----------------------------------------------------------------------
    // Collision events
    // -----------------------------------------------------------------------

    struct AlwaysHitProvider;

    impl CollisionProvider for AlwaysHitProvider {
        fn raycast(&self, prev: Vec3, curr: Vec3, layers: u32) -> Option<ParticleCollisionEvent> {
            assert_eq!(layers, 0xA5A5);
            Some(ParticleCollisionEvent {
                position: curr,
                normal: (prev - curr).normalize_or_zero(),
                collided: Some(Entity::new(42, 1)),
            })
        }
    }

    #[test]
    fn collision_events_are_captured_when_enabled_and_provider_hits() {
        let mut effect = point_effect(0.0, 10.0);
        effect.speed_range = (1.0, 1.0);
        effect.events.collision = true;
        effect.events.collision_layers = 0xA5A5;
        effect.bursts = vec![Burst {
            time: 0.0,
            count: 1,
            cycles: 0,
            interval: 0.0,
        }];

        let mut emitter = ParticleEmitter::new(Handle::new(AssetId::new()));
        emitter.max_particles = 10;
        let provider = AlwaysHitProvider;
        emitter.simulate_step_with_collision(
            &effect,
            0.1,
            Vec3::ZERO,
            |v| v,
            None,
            true,
            None,
            None,
            Some(&provider),
        );

        let events = emitter.collision_events();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].collided, Some(Entity::new(42, 1)));

        let drained = emitter.take_collision_events();
        assert_eq!(drained.len(), 1);
        assert!(emitter.collision_events().is_empty());
    }

    #[test]
    fn collision_events_not_captured_when_disabled() {
        let mut effect = point_effect(0.0, 10.0);
        effect.speed_range = (1.0, 1.0);
        effect.bursts = vec![Burst {
            time: 0.0,
            count: 1,
            cycles: 0,
            interval: 0.0,
        }];
        assert!(!effect.events.collision);

        let mut emitter = ParticleEmitter::new(Handle::new(AssetId::new()));
        emitter.max_particles = 10;
        let provider = AlwaysHitProvider;
        emitter.simulate_step_with_collision(
            &effect,
            0.1,
            Vec3::ZERO,
            |v| v,
            None,
            true,
            None,
            None,
            Some(&provider),
        );

        assert!(emitter.collision_events().is_empty());
    }

    // -----------------------------------------------------------------------
    // Off-screen culling toggle
    // -----------------------------------------------------------------------

    #[test]
    fn culled_emitter_keeps_simulating_when_off_screen_enabled() {
        // simulate_off_screen = true (default): a culled (visible = false)
        // emitter still advances elapsed and spawns.
        let effect = point_effect(100.0, 1000.0); // culling default = true
        let mut emitter = ParticleEmitter::new(Handle::new(AssetId::new()));
        emitter.max_particles = 1000;
        for _ in 0..10 {
            emitter.simulate_step_with(&effect, 0.1, Vec3::ZERO, |v| v, None, false, None, None);
        }
        assert!(
            (emitter.elapsed() - 1.0).abs() < 1e-5,
            "elapsed = {}",
            emitter.elapsed()
        );
        assert!(emitter.particle_count() > 0);
    }

    #[test]
    fn culled_emitter_freezes_when_off_screen_disabled() {
        // simulate_off_screen = false: a culled emitter freezes — elapsed stays
        // 0 and nothing spawns.
        let mut effect = point_effect(100.0, 1000.0);
        effect.culling.simulate_off_screen = false;
        let mut emitter = ParticleEmitter::new(Handle::new(AssetId::new()));
        emitter.max_particles = 1000;
        for _ in 0..10 {
            emitter.simulate_step_with(&effect, 0.1, Vec3::ZERO, |v| v, None, false, None, None);
        }
        assert_eq!(emitter.elapsed(), 0.0);
        assert_eq!(emitter.particle_count(), 0);

        // When visible again, it resumes (elapsed advances, particles spawn).
        emitter.simulate_step_with(&effect, 0.1, Vec3::ZERO, |v| v, None, true, None, None);
        assert!(emitter.elapsed() > 0.0);
        assert!(emitter.particle_count() > 0);
    }

    // -----------------------------------------------------------------------
    // Per-step spawn RNG decorrelation (sub-millisecond dt)
    // -----------------------------------------------------------------------

    /// A sphere-shape effect whose spawn position and speed are RNG-driven, so
    /// reused vs. distinct RNG streams are observable in the spawned particles.
    fn sphere_effect(spawn_rate: f32) -> ParticleEffect {
        ParticleEffect {
            spawn_rate,
            speed_range: (1.0, 5.0),
            lifetime_range: (1000.0, 1000.0),
            max_particles: 1000,
            shape: EmitterShapeDesc::Sphere { radius: 1.0 },
            ..Default::default()
        }
    }

    #[test]
    fn sub_millisecond_steps_draw_distinct_spawn_randomness() {
        // 100 us per step is sub-millisecond, so whole-millisecond stream
        // quantization mapped both steps onto the same RNG stream and made step
        // 2's spawns a carbon copy of step 1's. With microsecond resolution the
        // two steps draw distinct streams and spawn different particles.
        let dt = 0.0001_f32; // 100 us, < 1 ms
        let effect = sphere_effect(20_000.0); // 20000 * 0.0001 = 2 spawns/step

        let mut emitter = ParticleEmitter::new(Handle::new(AssetId::new()));
        emitter.seed = 12345;
        emitter.max_particles = 1000;

        // Step 1 spawns 2 particles (indices 0,1).
        step_3d(&mut emitter, &effect, dt, Vec3::ZERO);
        assert_eq!(emitter.particle_count(), 2);
        let s1 = [
            emitter.particles().positions()[0],
            emitter.particles().positions()[1],
        ];

        // Step 2 spawns 2 more (indices 2,3) from a sub-ms-later elapsed.
        step_3d(&mut emitter, &effect, dt, Vec3::ZERO);
        assert_eq!(emitter.particle_count(), 4);
        let s2 = [
            emitter.particles().positions()[2],
            emitter.particles().positions()[3],
        ];

        // The second step's spawns must not be a replay of the first step's
        // (which is exactly what the millisecond-quantized stream produced).
        assert!(
            s2[0] != s1[0] || s2[1] != s1[1],
            "consecutive sub-ms steps reused the same spawn RNG stream: {s1:?} vs {s2:?}"
        );
    }

    #[test]
    fn fixed_seed_and_step_sequence_replays_identically() {
        // Determinism guarantee: the same seed driven through the same step/dt
        // sequence (including sub-ms steps) must reproduce identical particle
        // state bit-for-bit, independent of the stream resolution change.
        let effect = sphere_effect(20_000.0);
        // A mix of sub-ms and normal steps.
        let dts = [0.0001_f32, 0.0001, 0.0002, 0.016, 0.0001, 0.005];

        let run = || {
            let mut e = ParticleEmitter::new(Handle::new(AssetId::new()));
            e.seed = 99;
            e.max_particles = 1000;
            for &dt in &dts {
                e.simulate_step(&effect, dt, Vec3::ZERO, |v| v);
            }
            (
                e.particles().positions().to_vec(),
                e.particles().velocities().to_vec(),
                e.particles().lifetimes().to_vec(),
            )
        };

        let (pos_a, vel_a, life_a) = run();
        let (pos_b, vel_b, life_b) = run();
        assert_eq!(pos_a, pos_b, "positions diverged across identical replays");
        assert_eq!(vel_a, vel_b, "velocities diverged across identical replays");
        assert_eq!(
            life_a, life_b,
            "lifetimes diverged across identical replays"
        );
        assert!(!pos_a.is_empty(), "expected the run to actually spawn");
    }

    // -----------------------------------------------------------------------
    // MeshSurface CPU spawn (resolve + cache + spawn ON the surface)
    // -----------------------------------------------------------------------
    //
    // The CPU analogue of the GPU `gpu_spawn_mesh_surface_quad_on_gpu` /
    // `..._no_data_falls_back_to_point_on_gpu` tests: a `MeshSurface` emitter must
    // spawn ON the mesh surface once its mesh resolves through the AssetServer (the
    // same resolve + per-mesh cache the GPU prepare path uses), and take the Point
    // fallback (origin) while the mesh is unresolved. Asserts the SAME bounds the
    // shape-level `mesh_surface_samples_on_quad` test asserts, but driven through
    // the cache + `simulate_step_with(..., mesh_data)` seam the ECS system uses.

    // `AssetServer` / `HandleState` come from the module-level imports via
    // `use super::*`; only the mesh-asset helpers are new here.
    use acacia_mesh::{encode_mesh, BoundingBox, Mesh, MeshLoader, VertexFormat};

    /// The unit quad in the XZ plane (two triangles, +Y normals) — identical to
    /// the `shape.rs::quad_mesh` and the GPU test's `unit_quad_mesh`.
    fn quad_mesh() -> Mesh {
        Mesh {
            positions: vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [1.0, 0.0, 1.0],
                [0.0, 0.0, 1.0],
            ],
            normals: vec![[0.0, 1.0, 0.0]; 4],
            uvs: Vec::new(),
            uv_sets: Vec::new(),
            colors: Vec::new(),
            tangents: Vec::new(),
            indices: vec![0, 1, 2, 0, 2, 3],
            bounds: BoundingBox {
                min: [0.0, 0.0, 0.0],
                max: [1.0, 0.0, 1.0],
            },
            vertex_format: VertexFormat::PositionNormal,
            lods: Vec::new(),
        }
    }

    /// An AssetServer with `MeshLoader` registered and `mesh` synchronously loaded
    /// under `id`, so `resolve_mesh_sample_data` finds it `Loaded` (mirrors the
    /// `load_from_bytes` setup in acacia-mesh / acacia-animation tests).
    fn server_with_loaded_mesh(id: AssetId, mesh: &Mesh) -> AssetServer {
        let mut server = AssetServer::new();
        server.register_loader(MeshLoader);
        let bytes = encode_mesh(mesh);
        let handle = server.load_from_bytes::<Mesh>(id, &bytes);
        assert_eq!(
            handle.state(),
            HandleState::Loaded,
            "test mesh must load synchronously"
        );
        server
    }

    /// A MeshSurface effect: zero speed keeps spawned particles AT their sampled
    /// surface position (no drift), so the position bounds are exactly the
    /// triangle bounds. Long lifetime so nothing dies before the assertions.
    fn mesh_surface_effect(mesh_id: AssetId) -> ParticleEffect {
        ParticleEffect {
            spawn_rate: 1000.0,
            speed_range: (0.0, 0.0),
            lifetime_range: (1000.0, 1000.0),
            max_particles: 1000,
            shape: EmitterShapeDesc::MeshSurface {
                mesh: acacia_core::AssetRef::new(mesh_id),
            },
            ..Default::default()
        }
    }

    #[test]
    fn mesh_surface_emitter_spawns_on_mesh_surface() {
        // Resolve the quad mesh through the AssetServer, cache its sampling data,
        // and run a MeshSurface emitter: every spawned particle must lie ON the
        // quad (y == 0, x/z in [0, 1]) — NOT at the origin (the inert fallback the
        // old `None` path produced). Same bounds the GPU quad test asserts.
        let mesh_id = AssetId::new();
        let mesh = quad_mesh();
        let server = server_with_loaded_mesh(mesh_id, &mesh);

        let mut cache = crate::shape::MeshSampleDataCache::new();
        let effect = mesh_surface_effect(mesh_id);

        let mut emitter = ParticleEmitter::new(Handle::new(mesh_id));
        emitter.seed = 7;
        emitter.max_particles = 1000;

        // Drive several steps so a few hundred particles spawn from the surface.
        let mut total_off_origin = 0u32;
        for _ in 0..10 {
            let EmitterShapeDesc::MeshSurface { mesh } = &effect.shape else {
                unreachable!("effect is MeshSurface");
            };
            let mesh_data = cache.get_or_build(&server, mesh.id());
            assert!(
                mesh_data.is_some(),
                "loaded mesh must resolve to sampling data"
            );
            emitter.simulate_step_with(
                &effect,
                0.01,
                Vec3::ZERO,
                |v| v,
                None,
                true,
                None,
                mesh_data,
            );
        }

        let count = emitter.particle_count() as usize;
        assert!(count > 0, "MeshSurface emitter must spawn particles");
        let positions = emitter.particles().positions();
        let velocities = emitter.particles().velocities();
        for i in 0..count {
            let pos = positions[i];
            // On the quad surface: in-plane (y == 0) and within the quad bounds.
            assert!(pos.y.abs() < 1e-4, "particle off the quad plane: {pos:?}");
            assert!(
                (-1e-4..=1.0 + 1e-4).contains(&pos.x),
                "particle x out of quad bounds: {pos:?}"
            );
            assert!(
                (-1e-4..=1.0 + 1e-4).contains(&pos.z),
                "particle z out of quad bounds: {pos:?}"
            );
            // Spawn direction is the quad's +Y face normal; speed is 0 so the
            // stored velocity is exactly zero (dir * 0). The KEY parity assertion
            // is the position landing on the surface rather than at the origin.
            assert!(velocities[i].abs_diff_eq(Vec3::ZERO, 1e-5));
            if pos != Vec3::ZERO {
                total_off_origin += 1;
            }
        }
        // The whole point of the fix: particles are spread over the surface, not
        // pinned to the origin (which is what the old None/Point fallback gave for
        // a loaded MeshSurface emitter). The quad does not pass through the origin
        // except at one corner vertex, so the vast majority are strictly off it.
        assert!(
            total_off_origin as f32 > 0.9 * count as f32,
            "expected particles spread across the surface, not at the origin \
             ({total_off_origin}/{count} off-origin)"
        );

        // The mesh sampling data was built once and cached (reused every frame),
        // mirroring the GPU per-mesh buffer cache (`mesh_cache_len == 1`).
        assert_eq!(cache.len(), 1, "mesh sampling data must be cached once");
        assert!(cache.contains(mesh_id));
    }

    #[test]
    fn mesh_surface_emitter_without_loaded_mesh_falls_back_to_point() {
        // CPU/GPU parity for the no-data path: with the mesh unresolved (not in the
        // AssetServer and no catalog entry), the cache yields None and the emitter
        // spawns at the origin (Point fallback) — the GPU's `mesh_triangle_count
        // == 0` behavior. Nothing is cached, so once the mesh loads the emitter
        // begins sampling the surface.
        let mesh_id = AssetId::new();
        let server = AssetServer::new(); // mesh never loaded / unknown
        let mut cache = crate::shape::MeshSampleDataCache::new();
        let effect = mesh_surface_effect(mesh_id);

        let mut emitter = ParticleEmitter::new(Handle::new(mesh_id));
        emitter.max_particles = 1000;

        let EmitterShapeDesc::MeshSurface { mesh } = &effect.shape else {
            unreachable!("effect is MeshSurface");
        };
        let mesh_data = cache.get_or_build(&server, mesh.id());
        assert!(
            mesh_data.is_none(),
            "an unresolved mesh must not yield sampling data"
        );
        emitter.simulate_step_with(
            &effect,
            0.01,
            Vec3::ZERO,
            |v| v,
            None,
            true,
            None,
            mesh_data,
        );

        let count = emitter.particle_count() as usize;
        assert!(count > 0, "Point fallback still spawns particles");
        let positions = emitter.particles().positions();
        for i in 0..count {
            assert_eq!(
                positions[i],
                Vec3::ZERO,
                "no-data MeshSurface must spawn at the origin (Point fallback)"
            );
        }
        // Nothing is cached for an unresolved mesh, so a later frame retries the
        // resolve once the mesh finishes loading.
        assert!(
            cache.is_empty(),
            "an unresolved mesh must not be cached (retried until Loaded)"
        );
    }
}
