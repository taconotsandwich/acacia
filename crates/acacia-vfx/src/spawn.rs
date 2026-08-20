//! Particle birth: continuous rate, scheduled bursts, and script-driven emits.
//!
//! Spawning is dimension-generic over [`ParticleVec`]. The shape produces a
//! *local* position + unit direction (see [`crate::shape`]); the caller supplies
//! the emitter's world position and a `rotate` closure that maps a local vector
//! into world space (identity when the transform has no usable rotation). New
//! particles are pushed with `world_pos = rotate(local) + emitter_pos` and
//! `velocity = rotate(dir) * speed`.
//!
//! Three sources feed one frame's spawn, all capacity-clamped against
//! `max_particles - count`:
//!
//! 1. **Rate** — a fractional accumulator (`accumulator += rate * dt`) so low
//!    rates don't quantize to zero. The integer part spawns; the fraction
//!    carries to the next frame. When the buffer is full the integer part is
//!    *not* re-folded into the accumulator beyond its natural fractional carry,
//!    matching the spec (capacity loss is dropped, the sub-1 remainder is kept).
//! 2. **Bursts** — one-shot or repeating [`Burst`]s whose scheduled time(s) fall
//!    in the half-open window `(elapsed_prev, elapsed_now]`.
//! 3. **Pending emits** — counts queued by `ParticleSystem3D::emit` (script
//!    `Emit(n)`), drained in full (subject to capacity) the same frame.

use crate::buffer::{ParticleBuffer, ParticleVec};
use crate::curve::Lerp;
use crate::effect::Burst;
use crate::modifier::{InheritMode, Modifier};
use crate::rng::Rng;

/// How a new particle is positioned/oriented relative to the emitter.
///
/// Bundles the world-space emitter position with a closure that rotates a
/// local-space vector (the shape's sampled position offset and direction) into
/// world space. Keeping the rotation as a closure lets this stay generic over
/// `V`: the 3D path applies a `Quat`, the 2D path a scalar angle, and tests an
/// identity map — without `ParticleVec` needing to know about rotations.
pub struct SpawnTransform<V, R>
where
    V: ParticleVec,
    R: Fn(V) -> V,
{
    /// World-space position of the emitter this frame.
    pub world_pos: V,
    /// Emitter velocity this frame (for `InheritVelocity::Initial`).
    pub world_vel: V,
    /// Rotate a local-space vector into world space.
    pub rotate: R,
}

/// Inputs describing *what* to spawn, shared by every spawn source.
///
/// `sample` returns a `(local_position, unit_direction)` pair — the dimension's
/// [`EmitterShape`](crate::shape) sampling closure, already bound to its mesh
/// data where relevant. Keeping it a closure means `spawn.rs` does not need to
/// branch on 2D vs 3D shapes.
pub struct SpawnParams<'a, V, S>
where
    V: ParticleVec + Lerp,
    S: FnMut(&mut Rng) -> (V, V),
{
    /// Inclusive `(min, max)` initial speed range.
    pub speed_range: (f32, f32),
    /// Inclusive `(min, max)` particle lifetime range.
    pub lifetime_range: (f32, f32),
    /// Samples a `(local_pos, dir)` pair from the emitter shape.
    pub sample: S,
    /// The emitter's modifier list, scanned for `InheritVelocity::Initial`.
    pub modifiers: &'a [Modifier<V>],
}

/// Spawn one particle from a sampled `(local_pos, dir)` pair.
///
/// Returns `true` if the particle was pushed, `false` if the buffer is full.
fn spawn_one<V, S, R>(
    particles: &mut ParticleBuffer<V>,
    params: &mut SpawnParams<'_, V, S>,
    transform: &SpawnTransform<V, R>,
    rng: &mut Rng,
    inherit_initial: V,
) -> bool
where
    V: ParticleVec + Lerp,
    S: FnMut(&mut Rng) -> (V, V),
    R: Fn(V) -> V,
{
    if particles.is_full() {
        return false;
    }
    let (local_pos, dir) = (params.sample)(rng);
    // `speed_range`/`lifetime_range` are untrusted asset fields. A non-finite
    // sample would otherwise put NaN velocity (and thus NaN position) into the
    // render buffer, and a NaN lifetime can never be collected by `kill_expired`
    // (`age >= NaN` is always false), stranding a corrupt particle forever.
    // Coerce to sane finite values: speed falls back to 0 (emitter-inherited
    // velocity only); a non-finite or negative lifetime becomes 0, so the
    // particle is collected on the next kill pass.
    let speed = sanitize_speed(rng.range(params.speed_range.0, params.speed_range.1));
    let world_pos = (transform.rotate)(local_pos) + transform.world_pos;
    // Initial velocity = oriented direction * speed, plus any inherited
    // emitter velocity (InheritVelocity::Initial, pre-summed by the caller).
    let velocity = (transform.rotate)(dir) * speed + inherit_initial;
    let lifetime = sanitize_lifetime(rng.range(params.lifetime_range.0, params.lifetime_range.1));
    particles.push(world_pos, velocity, lifetime).is_some()
}

/// Coerce a sampled particle speed to a finite value (non-finite -> 0), so an
/// untrusted `speed_range` can't inject NaN/inf velocity into the simulation.
///
/// Shared with the GPU backend, which sanitizes the `speed_range` endpoints in
/// `SimParams::from_effect` before uploading them to the spawn shader.
#[inline]
pub(crate) fn sanitize_speed(speed: f32) -> f32 {
    if speed.is_finite() {
        speed
    } else {
        0.0
    }
}

/// Coerce a sampled particle lifetime to a finite, non-negative value
/// (non-finite or negative -> 0). On the CPU a 0 lifetime is collected on the
/// next `kill_expired` pass (`age >= 0.0`), so garbage asset data dies promptly
/// instead of stranding an un-killable particle.
///
/// Shared with the GPU backend, which sanitizes the `lifetime_range` endpoints
/// in `SimParams::from_effect`. (On the GPU the kill predicate is
/// `lifetime > 0.0 && age >= lifetime`, so a sanitized 0 is treated as an
/// intentionally-immortal particle rather than dying — a pre-existing
/// CPU/GPU `lifetime == 0` semantic difference. What matters for safety is only
/// that no NaN/inf reaches the simulation, which this guarantees on both paths.)
#[inline]
pub(crate) fn sanitize_lifetime(lifetime: f32) -> f32 {
    if lifetime.is_finite() {
        lifetime.max(0.0)
    } else {
        0.0
    }
}

/// Sum the `InheritVelocity::Initial` contribution from the modifier list.
///
/// `Initial` inheritance is applied once, at spawn (the per-frame `apply` path
/// treats it as a no-op — see [`Modifier::InheritVelocity`]). Multiple
/// `Initial` modifiers sum.
fn initial_inherited_velocity<V: ParticleVec + Lerp>(
    modifiers: &[Modifier<V>],
    emitter_vel: V,
) -> V {
    let mut sum = V::zero();
    for m in modifiers {
        if let Modifier::InheritVelocity {
            factor,
            mode: InheritMode::Initial,
        } = m
        {
            sum = sum + emitter_vel * *factor;
        }
    }
    sum
}

/// Advance the continuous-rate accumulator and return how many whole particles
/// it releases this frame (the integer part), leaving the sub-1 fraction in
/// `accumulator` for the next frame.
///
/// This is the single source of truth for the rate accumulator arithmetic,
/// shared by the CPU [`spawn_rate`] path and the GPU spawn-count path
/// (`crate::gpu`), so the two backends release identical counts for the same
/// timeline.
pub fn rate_spawn_count(accumulator: &mut f32, spawn_rate: f32, dt: f32) -> u32 {
    // Fold only a finite, positive increment into the accumulator. `spawn_rate`
    // is untrusted `ParticleEffect` asset data: a NaN/inf rate would otherwise
    // poison the accumulator permanently (`NaN < 1.0` is false, so the floor/sub
    // path leaves it NaN), silently killing continuous emission for the rest of
    // the emitter's life. A negative rate contributes nothing rather than
    // draining the fractional carry. Mirrors the dt finiteness guard in
    // `simulate`. (Shared by the CPU and GPU spawn-count paths.)
    let increment = spawn_rate * dt;
    if increment.is_finite() && increment > 0.0 {
        *accumulator += increment;
    }
    if *accumulator < 1.0 {
        return 0;
    }
    let whole = accumulator.floor();
    *accumulator -= whole;
    whole as u32
}

/// Total particles all `bursts` release in the window `(prev, now]` (lower bound
/// inclusive when `include_start`), summing each burst's fires × its count.
///
/// The CPU-vs-GPU shared count path for bursts; uses the same
/// [`burst_fires_in_window`] kernel the CPU spawner uses.
pub fn burst_spawn_count(
    bursts: &[Burst],
    elapsed_prev: f32,
    elapsed_now: f32,
    include_start: bool,
) -> u32 {
    let mut total = 0u32;
    for burst in bursts {
        let fires = burst_fires_in_window(burst, elapsed_prev, elapsed_now, include_start);
        total = total.saturating_add(fires.saturating_mul(burst.count));
    }
    total
}

/// Spawn from the continuous rate accumulator, capacity-clamped.
///
/// Advances `accumulator` by `spawn_rate * dt`, spawns the integer part (capped
/// by remaining capacity), and leaves the sub-1 fraction in `accumulator` for
/// the next frame. Returns the number spawned.
#[allow(clippy::too_many_arguments)]
pub fn spawn_rate<V, S, R>(
    particles: &mut ParticleBuffer<V>,
    accumulator: &mut f32,
    spawn_rate: f32,
    max_particles: u32,
    dt: f32,
    params: &mut SpawnParams<'_, V, S>,
    transform: &SpawnTransform<V, R>,
    rng: &mut Rng,
) -> u32
where
    V: ParticleVec + Lerp,
    S: FnMut(&mut Rng) -> (V, V),
    R: Fn(V) -> V,
{
    let requested = rate_spawn_count(accumulator, spawn_rate, dt);
    if requested == 0 {
        return 0;
    }
    let capacity_left = max_particles.saturating_sub(particles.count());
    let to_spawn = requested.min(capacity_left);

    let inherit = initial_inherited_velocity(params.modifiers, transform.world_vel);
    let mut spawned = 0;
    for _ in 0..to_spawn {
        if !spawn_one(particles, params, transform, rng, inherit) {
            break;
        }
        spawned += 1;
    }
    spawned
}

/// Number of times a [`Burst`] fires in the window between `prev` and `now`.
///
/// A burst fires at `time, time + interval, time + 2*interval, ...` for
/// `cycles + 1` total fires (`cycles == 0` is a single one-shot). The window is
/// half-open — `prev < t <= now` — so each fire is counted exactly once across
/// frames and never re-fires on the `t == prev` boundary handled last frame.
///
/// `include_start` makes the lower bound *inclusive* (`prev <= t <= now`). The
/// simulate step sets it on the emitter's very first frame (`prev == 0`) so a
/// burst scheduled at `time == 0` fires on that frame — without it, the first
/// window `(0, dt]` would skip `t == 0` and the burst would never fire.
fn burst_fires_in_window(burst: &Burst, prev: f32, now: f32, include_start: bool) -> u32 {
    // Total scheduled fires for this burst (cycles == 0 => 1).
    let total_fires = burst.cycles.saturating_add(1);
    let interval = burst.interval;

    let in_window = |t: f32| {
        let lower = if include_start { prev <= t } else { prev < t };
        lower && t <= now
    };

    // Without a positive interval, all cycles collapse onto `burst.time`: the
    // burst fires once (its `count`) when `time` first enters the window.
    if interval <= 0.0 {
        return if in_window(burst.time) { 1 } else { 0 };
    }

    let mut fires = 0;
    for k in 0..total_fires {
        let t = burst.time + interval * k as f32;
        if in_window(t) {
            fires += 1;
        }
    }
    fires
}

/// Fire every burst whose scheduled time(s) fall in the window between
/// `elapsed_prev` and `elapsed_now` (half-open, or inclusive of the lower bound
/// when `include_start`; see [`burst_fires_in_window`]).
///
/// Each fire spawns `burst.count` particles (capacity-clamped). Returns the
/// total spawned across all bursts this frame.
#[allow(clippy::too_many_arguments)]
pub fn spawn_bursts<V, S, R>(
    particles: &mut ParticleBuffer<V>,
    bursts: &[Burst],
    max_particles: u32,
    elapsed_prev: f32,
    elapsed_now: f32,
    include_start: bool,
    params: &mut SpawnParams<'_, V, S>,
    transform: &SpawnTransform<V, R>,
    rng: &mut Rng,
) -> u32
where
    V: ParticleVec + Lerp,
    S: FnMut(&mut Rng) -> (V, V),
    R: Fn(V) -> V,
{
    let inherit = initial_inherited_velocity(params.modifiers, transform.world_vel);
    let mut spawned = 0;
    for burst in bursts {
        let fires = burst_fires_in_window(burst, elapsed_prev, elapsed_now, include_start);
        for _ in 0..fires {
            for _ in 0..burst.count {
                if particles.count() >= max_particles {
                    break;
                }
                if !spawn_one(particles, params, transform, rng, inherit) {
                    break;
                }
                spawned += 1;
            }
        }
    }
    spawned
}

/// Spawn `count` particles immediately (script-driven `Emit(n)`), capacity-clamped.
///
/// Returns the number actually spawned (fewer than `count` when the buffer
/// fills).
pub fn spawn_pending<V, S, R>(
    particles: &mut ParticleBuffer<V>,
    count: u32,
    max_particles: u32,
    params: &mut SpawnParams<'_, V, S>,
    transform: &SpawnTransform<V, R>,
    rng: &mut Rng,
) -> u32
where
    V: ParticleVec + Lerp,
    S: FnMut(&mut Rng) -> (V, V),
    R: Fn(V) -> V,
{
    let capacity_left = max_particles.saturating_sub(particles.count());
    let to_spawn = count.min(capacity_left);
    let inherit = initial_inherited_velocity(params.modifiers, transform.world_vel);
    let mut spawned = 0;
    for _ in 0..to_spawn {
        if !spawn_one(particles, params, transform, rng, inherit) {
            break;
        }
        spawned += 1;
    }
    spawned
}

#[cfg(test)]
#[path = "tests/spawn/mod.rs"]
mod tests;
