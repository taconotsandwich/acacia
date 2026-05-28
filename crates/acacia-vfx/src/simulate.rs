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
use acacia_ecs::{GlobalTransform, GlobalTransform2D, Query, Res};
use acacia_loader::{AssetServer, HandleState};
use glam::{Vec2, Vec3};

use crate::buffer::{ParticleBuffer, ParticleVec};
use crate::curve::Lerp;
use crate::effect::ParticleEffect;
use crate::emitter::{EmitterState, ParticleBackend, ParticleEmitter, ParticleEmitter2D};
use crate::kill::kill_expired;
use crate::modifier::{Modifier, ModifierContext};
use crate::rng::Rng;
use crate::spawn::{spawn_bursts, spawn_pending, spawn_rate, SpawnParams, SpawnTransform};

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
}

/// Advance one emitter by `dt`, returning early for non-simulating emitters.
///
/// Steps (matching the module-level ordering):
/// 1. Skip unless `Playing` on the `Cpu` backend.
/// 2. Ensure buffer capacity == `max_particles` (lazy first-run sizing).
/// 3. Advance `elapsed` and derive this frame's emitter velocity from the
///    world-position delta (`(pos - last_pos) / dt`), then record `last_pos`.
/// 4. Spawn: continuous rate (fractional accumulator) + scheduled bursts +
///    drained pending emits.
/// 5. `age += dt` for all live particles.
/// 6. Apply each modifier in author order.
/// 7. `pos += vel * dt`.
/// 8. Kill expired particles.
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
    if inputs.backend == ParticleBackend::Gpu || inputs.state != EmitterState::Playing {
        // Keep last_world_pos current so velocity doesn't spike when the
        // emitter resumes after a pause/teleport.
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
    *state.elapsed += dt;
    let elapsed_now = *state.elapsed;
    // On the emitter's first step (elapsed starts at 0; restart() resets it),
    // bursts scheduled at time == 0 must fire — include the window's lower
    // bound so `(0, dt]` becomes `[0, dt]` just this once.
    let include_burst_start = elapsed_prev == 0.0;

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
            inputs.effect.spawn_rate,
            inputs.max_particles,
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
            inputs.max_particles,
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
            inputs.max_particles,
            &mut params,
            &transform,
            &mut rng,
        );
        *state.pending_emit = 0;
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
    let count = state.particles.count() as usize;
    for i in 0..count {
        let v = state.particles.velocities()[i];
        let p = state.particles.positions()[i];
        state.particles.positions_mut()[i] = p + v * dt;
    }

    // 8. Kill expired particles.
    kill_expired(state.particles);
}

/// Fold an `elapsed` time into an RNG stream offset.
///
/// Spawning re-seeds each step from `seed + f(elapsed_prev)` so a given seed +
/// timeline replays identically while successive frames still draw distinct
/// values. Quantizing to milliseconds keeps the mapping stable against tiny
/// float jitter in `elapsed`.
fn elapsed_to_stream(elapsed: f32) -> u64 {
    // Milliseconds, clamped to non-negative, as a stable per-frame stream id.
    (elapsed.max(0.0) * 1000.0) as u64
}

// ---------------------------------------------------------------------------
// Per-dimension shape samplers (used by the emitter `simulate_step` method)
// ---------------------------------------------------------------------------

/// Build a `(local_pos, dir)` sampler for a concrete 3D shape.
///
/// Mesh-surface shapes need precomputed [`MeshSampleData`](crate::shape::MeshSampleData);
/// resolving meshes is a later unit, so `MeshSurface` samples with `None` here
/// and falls back to point behavior (documented on the shape). The closure
/// owns the shape so it has no borrow tie to the emitter.
pub fn sample_shape_3d(
    shape: crate::shape::EmitterShape3D,
) -> impl FnMut(&mut Rng) -> (Vec3, Vec3) {
    move |rng| shape.sample(rng, None)
}

/// Build a `(local_pos, dir)` sampler for a concrete 2D shape.
pub fn sample_shape_2d(
    shape: crate::shape::EmitterShape2D,
) -> impl FnMut(&mut Rng) -> (Vec2, Vec2) {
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

/// `Update`-phase system: simulate every 3D CPU particle emitter.
///
/// Reads `Res<Time>` for the frame delta and `Res<AssetServer>` to resolve each
/// emitter's [`ParticleEffect`]; reads `&GlobalTransform` for the emitter world
/// position (and rotation, applied to spawned particles). Emitters with an
/// unloaded effect are skipped.
pub fn particle_simulate_3d(
    mut emitters: Query<'_, (&'static mut ParticleEmitter, &'static GlobalTransform)>,
    time: Option<Res<'_, Time>>,
    server: Option<Res<'_, AssetServer>>,
) {
    let dt = time.map_or(0.0, |time| time.delta_secs());
    let Some(server) = server else {
        return;
    };
    for (emitter, transform) in emitters.iter_mut() {
        let Some(effect) = resolve_effect(&server, emitter.effect.id()) else {
            continue;
        };
        let rotation = transform.rotation;
        emitter.simulate_step(&effect, dt, transform.position, move |v: Vec3| rotation * v);
    }
}

/// `Update`-phase system: simulate every 2D CPU particle emitter.
///
/// The 2D analogue of [`particle_simulate_3d`], reading `&GlobalTransform2D`
/// for the emitter world position and (scalar) rotation. Spawned particle
/// directions are rotated by that angle in the XY plane.
pub fn particle_simulate_2d(
    mut emitters: Query<'_, (&'static mut ParticleEmitter2D, &'static GlobalTransform2D)>,
    time: Option<Res<'_, Time>>,
    server: Option<Res<'_, AssetServer>>,
) {
    let dt = time.map_or(0.0, |time| time.delta_secs());
    let Some(server) = server else {
        return;
    };
    for (emitter, transform) in emitters.iter_mut() {
        let Some(effect) = resolve_effect(&server, emitter.effect.id()) else {
            continue;
        };
        let (sin, cos) = transform.rotation.sin_cos();
        emitter.simulate_step(&effect, dt, transform.position, move |v: Vec2| {
            Vec2::new(v.x * cos - v.y * sin, v.x * sin + v.y * cos)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effect::{Burst, EmitterShapeDesc, ModifierDesc};
    use crate::emitter::ParticleEmitter;
    use acacia_core::AssetId;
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
}
