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
//! 3. **Pending emits** — counts queued by `ParticleEmitter::emit` (script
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
mod tests {
    use super::*;
    use glam::{Vec2, Vec3};

    /// Identity transform at the origin (no rotation, zero emitter velocity).
    fn identity_transform<V: ParticleVec>() -> SpawnTransform<V, impl Fn(V) -> V> {
        SpawnTransform {
            world_pos: V::zero(),
            world_vel: V::zero(),
            rotate: |v| v,
        }
    }

    /// A fixed-direction shape sampler: position ZERO, direction +X-like.
    fn point_sampler<V: ParticleVec>() -> impl FnMut(&mut Rng) -> (V, V) {
        move |_rng| (V::zero(), V::zero())
    }

    fn params<'a, V, S>(sample: S, modifiers: &'a [Modifier<V>]) -> SpawnParams<'a, V, S>
    where
        V: ParticleVec + Lerp,
        S: FnMut(&mut Rng) -> (V, V),
    {
        SpawnParams {
            speed_range: (1.0, 1.0),
            lifetime_range: (1.0, 1.0),
            sample,
            modifiers,
        }
    }

    #[test]
    fn accumulator_spawns_exact_count_over_steps() {
        // rate = 100, dt = 0.01 => exactly 1 per step => 100 over 100 steps.
        let mut buf = ParticleBuffer::<Vec3>::with_capacity(1000);
        let mut acc = 0.0;
        let mods: Vec<Modifier<Vec3>> = Vec::new();
        let xform = identity_transform::<Vec3>();
        let mut rng = Rng::new(1);
        for _ in 0..100 {
            let mut p = params(point_sampler::<Vec3>(), &mods);
            spawn_rate(
                &mut buf, &mut acc, 100.0, 1000, 0.01, &mut p, &xform, &mut rng,
            );
        }
        assert_eq!(buf.count(), 100);
    }

    #[test]
    fn accumulator_carries_fractional_remainder() {
        // rate = 0.5, dt = 1.0 => +0.5 per step. No spawn on step 1 (acc 0.5),
        // one spawn on step 2 (acc 1.0 -> floor 1, carry 0.0).
        let mut buf = ParticleBuffer::<Vec3>::with_capacity(10);
        let mut acc = 0.0;
        let mods: Vec<Modifier<Vec3>> = Vec::new();
        let xform = identity_transform::<Vec3>();
        let mut rng = Rng::new(2);

        let mut p = params(point_sampler::<Vec3>(), &mods);
        let n1 = spawn_rate(&mut buf, &mut acc, 0.5, 10, 1.0, &mut p, &xform, &mut rng);
        assert_eq!(n1, 0);
        assert!((acc - 0.5).abs() < 1e-6);

        let mut p = params(point_sampler::<Vec3>(), &mods);
        let n2 = spawn_rate(&mut buf, &mut acc, 0.5, 10, 1.0, &mut p, &xform, &mut rng);
        assert_eq!(n2, 1);
        assert!(acc.abs() < 1e-6);
        assert_eq!(buf.count(), 1);
    }

    #[test]
    fn capacity_clamp_keeps_fractional_carry() {
        // Buffer holds 2, rate asks for 5 this frame. Spawn 2, drop 3, but the
        // accumulator still carries only its sub-1 fraction (0.0 here).
        let mut buf = ParticleBuffer::<Vec2>::with_capacity(2);
        let mut acc = 0.0;
        let mods: Vec<Modifier<Vec2>> = Vec::new();
        let xform = identity_transform::<Vec2>();
        let mut rng = Rng::new(3);
        let mut p = params(point_sampler::<Vec2>(), &mods);
        // rate*dt = 5.0.
        let n = spawn_rate(&mut buf, &mut acc, 5.0, 2, 1.0, &mut p, &xform, &mut rng);
        assert_eq!(n, 2);
        assert_eq!(buf.count(), 2);
        assert!(buf.is_full());
        // No panic / OOB, fractional carry is 0.
        assert!(acc.abs() < 1e-6);
    }

    #[test]
    fn burst_one_shot_fires_once_on_crossing() {
        // count = 50, time = 0, cycles = 0: fires on the first step (window
        // [0, dt] with include_start), never again.
        let mut buf = ParticleBuffer::<Vec3>::with_capacity(1000);
        let mods: Vec<Modifier<Vec3>> = Vec::new();
        let xform = identity_transform::<Vec3>();
        let mut rng = Rng::new(4);
        let bursts = [Burst {
            time: 0.0,
            count: 50,
            cycles: 0,
            interval: 0.0,
        }];
        // First step: elapsed 0 -> 0.016, include_start = true => fires at t=0.
        let mut p = params(point_sampler::<Vec3>(), &mods);
        let n = spawn_bursts(
            &mut buf, &bursts, 1000, 0.0, 0.016, true, &mut p, &xform, &mut rng,
        );
        assert_eq!(n, 50);
        assert_eq!(buf.count(), 50);

        // Subsequent frames never re-fire (half-open, include_start = false).
        let mut p = params(point_sampler::<Vec3>(), &mods);
        let n2 = spawn_bursts(
            &mut buf, &bursts, 1000, 0.016, 1.0, false, &mut p, &xform, &mut rng,
        );
        assert_eq!(n2, 0);
        let mut p = params(point_sampler::<Vec3>(), &mods);
        let n3 = spawn_bursts(
            &mut buf, &bursts, 1000, 1.0, 2.0, false, &mut p, &xform, &mut rng,
        );
        assert_eq!(n3, 0);
        assert_eq!(buf.count(), 50);
    }

    #[test]
    fn burst_at_time_zero_does_not_fire_without_include_start() {
        // Off the first frame, a half-open window (0, dt] must skip t == 0.
        let burst = Burst {
            time: 0.0,
            count: 5,
            cycles: 0,
            interval: 0.0,
        };
        assert_eq!(burst_fires_in_window(&burst, 0.0, 0.016, false), 0);
        assert_eq!(burst_fires_in_window(&burst, 0.0, 0.016, true), 1);
    }

    #[test]
    fn burst_repeats_with_interval() {
        // time = 1, cycles = 2 (=> 3 fires), interval = 1 => fires at t=1,2,3.
        let burst = Burst {
            time: 1.0,
            count: 10,
            cycles: 2,
            interval: 1.0,
        };
        // Window (0, 1.5] catches the t=1 fire only.
        assert_eq!(burst_fires_in_window(&burst, 0.0, 1.5, false), 1);
        // Window (1.5, 3.0] catches t=2 and t=3.
        assert_eq!(burst_fires_in_window(&burst, 1.5, 3.0, false), 2);
        // Window (3.0, 100.0] catches nothing more.
        assert_eq!(burst_fires_in_window(&burst, 3.0, 100.0, false), 0);
        // A wide first window catches all 3.
        assert_eq!(burst_fires_in_window(&burst, -1.0, 10.0, false), 3);
    }

    #[test]
    fn burst_count_is_capacity_clamped() {
        // Burst wants 50 but only 8 slots are free.
        let mut buf = ParticleBuffer::<Vec3>::with_capacity(8);
        let mods: Vec<Modifier<Vec3>> = Vec::new();
        let xform = identity_transform::<Vec3>();
        let mut rng = Rng::new(5);
        let bursts = [Burst {
            time: 0.0,
            count: 50,
            cycles: 0,
            interval: 0.0,
        }];
        let mut p = params(point_sampler::<Vec3>(), &mods);
        let n = spawn_bursts(
            &mut buf, &bursts, 8, 0.0, 0.016, true, &mut p, &xform, &mut rng,
        );
        assert_eq!(n, 8);
        assert!(buf.is_full());
    }

    #[test]
    fn pending_drains_subject_to_capacity() {
        let mut buf = ParticleBuffer::<Vec2>::with_capacity(4);
        let mods: Vec<Modifier<Vec2>> = Vec::new();
        let xform = identity_transform::<Vec2>();
        let mut rng = Rng::new(6);
        let mut p = params(point_sampler::<Vec2>(), &mods);
        let n = spawn_pending(&mut buf, 10, 4, &mut p, &xform, &mut rng);
        assert_eq!(n, 4);
        assert_eq!(buf.count(), 4);
    }

    #[test]
    fn spawn_translates_position_by_emitter_world_pos() {
        let mut buf = ParticleBuffer::<Vec3>::with_capacity(1);
        let mods: Vec<Modifier<Vec3>> = Vec::new();
        let xform = SpawnTransform {
            world_pos: Vec3::new(10.0, 20.0, 30.0),
            world_vel: Vec3::ZERO,
            rotate: |v| v,
        };
        let mut rng = Rng::new(7);
        // Shape sample: local pos ZERO, dir +Z.
        let mut p = SpawnParams {
            speed_range: (2.0, 2.0),
            lifetime_range: (5.0, 5.0),
            sample: |_rng: &mut Rng| (Vec3::ZERO, Vec3::Z),
            modifiers: &mods,
        };
        let n = spawn_pending(&mut buf, 1, 1, &mut p, &xform, &mut rng);
        assert_eq!(n, 1);
        // Position translated to the emitter; velocity = dir * speed.
        assert_eq!(buf.positions()[0], Vec3::new(10.0, 20.0, 30.0));
        assert_eq!(buf.velocities()[0], Vec3::new(0.0, 0.0, 2.0));
        assert_eq!(buf.lifetimes()[0], 5.0);
    }

    #[test]
    fn inherit_velocity_initial_added_at_spawn() {
        let mut buf = ParticleBuffer::<Vec3>::with_capacity(1);
        // factor 0.5 of emitter velocity (0,0,10) => +(0,0,5).
        let mods = vec![Modifier::InheritVelocity {
            factor: 0.5,
            mode: InheritMode::Initial,
        }];
        let xform = SpawnTransform {
            world_pos: Vec3::ZERO,
            world_vel: Vec3::new(0.0, 0.0, 10.0),
            rotate: |v| v,
        };
        let mut rng = Rng::new(8);
        let mut p = SpawnParams {
            speed_range: (1.0, 1.0),
            lifetime_range: (1.0, 1.0),
            sample: |_rng: &mut Rng| (Vec3::ZERO, Vec3::X),
            modifiers: &mods,
        };
        spawn_pending(&mut buf, 1, 1, &mut p, &xform, &mut rng);
        // velocity = dir*speed (1,0,0) + inherited (0,0,5).
        assert_eq!(buf.velocities()[0], Vec3::new(1.0, 0.0, 5.0));
    }

    #[test]
    fn inherit_velocity_current_is_not_applied_at_spawn() {
        // Only `Initial` is folded in at spawn; `Current` is a per-frame modifier.
        let mods = vec![Modifier::InheritVelocity {
            factor: 1.0,
            mode: InheritMode::Current,
        }];
        let inherited = initial_inherited_velocity(&mods, Vec3::new(9.0, 9.0, 9.0));
        assert_eq!(inherited, Vec3::ZERO);
    }

    // -- Shared count helpers (used by both CPU and GPU spawn paths) --

    #[test]
    fn rate_spawn_count_matches_accumulator() {
        // rate 100, dt 0.01 => 1 per step (carry never reaches a second whole).
        let mut acc = 0.0;
        let mut total = 0u32;
        for _ in 0..100 {
            total += rate_spawn_count(&mut acc, 100.0, 0.01);
        }
        assert_eq!(total, 100);
        assert!(acc.abs() < 1e-4);
    }

    #[test]
    fn rate_spawn_count_carries_fraction() {
        // rate 0.5, dt 1.0 => 0 then 1 (carry crosses 1.0 on the second call).
        let mut acc = 0.0;
        assert_eq!(rate_spawn_count(&mut acc, 0.5, 1.0), 0);
        assert!((acc - 0.5).abs() < 1e-6);
        assert_eq!(rate_spawn_count(&mut acc, 0.5, 1.0), 1);
        assert!(acc.abs() < 1e-6);
    }

    #[test]
    fn rate_spawn_count_ignores_non_finite_rate() {
        // A NaN or inf rate (malformed asset) must not poison the accumulator or
        // spawn anything; a valid call afterwards resumes from the clean carry.
        let mut acc = 0.0;
        assert_eq!(rate_spawn_count(&mut acc, f32::NAN, 0.016), 0);
        assert!(
            acc.is_finite() && acc == 0.0,
            "NaN rate poisoned accumulator"
        );
        assert_eq!(rate_spawn_count(&mut acc, f32::INFINITY, 0.016), 0);
        assert!(
            acc.is_finite() && acc == 0.0,
            "inf rate poisoned accumulator"
        );

        // Pre-existing carry survives a poisoned call and continuous emission
        // recovers on the next valid frame.
        let mut acc = 0.75;
        assert_eq!(rate_spawn_count(&mut acc, f32::NAN, 0.016), 0);
        assert!((acc - 0.75).abs() < 1e-6);
        assert_eq!(rate_spawn_count(&mut acc, 100.0, 0.01), 1);
    }

    #[test]
    fn rate_spawn_count_ignores_negative_rate() {
        // A negative rate contributes nothing and never drains the carry.
        let mut acc = 0.5;
        assert_eq!(rate_spawn_count(&mut acc, -100.0, 0.5), 0);
        assert!((acc - 0.5).abs() < 1e-6);
    }

    #[test]
    fn spawn_one_sanitizes_non_finite_speed_and_lifetime() {
        // Malformed speed/lifetime ranges must not put NaN into the buffer.
        let mut buf = ParticleBuffer::<Vec3>::with_capacity(4);
        let mut acc = 0.0;
        let mods: Vec<Modifier<Vec3>> = Vec::new();
        let xform = identity_transform::<Vec3>();
        let mut rng = Rng::new(7);
        let mut p = SpawnParams {
            speed_range: (f32::NAN, f32::NAN),
            lifetime_range: (f32::INFINITY, f32::INFINITY),
            sample: point_sampler::<Vec3>(),
            modifiers: &mods,
        };
        let n = spawn_rate(&mut buf, &mut acc, 1.0, 4, 1.0, &mut p, &xform, &mut rng);
        assert_eq!(n, 1);
        assert!(buf.velocities()[0].is_finite(), "NaN speed leaked velocity");
        assert!(buf.positions()[0].is_finite(), "NaN speed leaked position");
        let lifetime = buf.lifetimes()[0];
        assert!(
            lifetime.is_finite() && lifetime >= 0.0,
            "lifetime not sanitized"
        );
    }

    #[test]
    fn burst_spawn_count_sums_fires_times_count() {
        // One burst of 50 at t=0 fires once in the inclusive-start first window.
        let bursts = [Burst {
            time: 0.0,
            count: 50,
            cycles: 0,
            interval: 0.0,
        }];
        assert_eq!(burst_spawn_count(&bursts, 0.0, 0.016, true), 50);
        // Half-open windows past t=0 fire nothing.
        assert_eq!(burst_spawn_count(&bursts, 0.016, 1.0, false), 0);

        // Repeating burst (3 fires of 10) all caught in a wide window = 30.
        let repeating = [Burst {
            time: 1.0,
            count: 10,
            cycles: 2,
            interval: 1.0,
        }];
        assert_eq!(burst_spawn_count(&repeating, -1.0, 10.0, false), 30);
    }
}
