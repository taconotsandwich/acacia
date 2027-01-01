use acacia_core::Vector3;
use acacia_core::engine::{ToGlam, ToScript};

use crate::buffer::ParticleBuffer;
use crate::compiled::CompiledEffect;
use crate::compiled::ops::{Op, sheet_frame};
use crate::compiled::values::EvalContext;
use crate::emitter::core::StepScratch;
use crate::events::kit::ParticleEvents;
use crate::events::{CollisionConfig, CollisionProvider};
use crate::random::ParticleRandom;
use crate::space::{SimFrame, SimVec};

use super::collision::bounce;
use super::core::finite;

// ---------------------------------------------------------------------------
// Op execution, integration and retirement
// ---------------------------------------------------------------------------

/// What every op reads besides the particles.
pub(crate) struct OpContext<'a, V: SimVec> {
    pub dt: f32,
    /// Seconds since playback started (scrolls noise).
    pub time: f32,
    pub frame: SimFrame<V>,
    /// World-space emitter velocity.
    pub emitter_velocity: V,
    pub eval: EvalContext<'a>,
}

impl<V: SimVec> OpContext<'_, V> {
    /// A world-space vector value in storage space.
    fn world_vector(&self, value: Vector3) -> V {
        self.frame.vector_from_world(V::from_vec3(value))
    }

    /// A vector value authored in `local` (emitter) or world space, in
    /// storage space.
    fn spaced_vector(&self, value: Vector3, local: bool) -> V {
        if local {
            self.frame.vector_from_emitter(V::from_vec3(value))
        } else {
            self.world_vector(value)
        }
    }
}

/// Run `effect`'s ops over every live particle, in authored order.
///
/// Velocity ops change each particle's velocity; offset ops fill
/// `scratch.offset`, which [`integrate`] adds to this step's motion only.
/// Color and size are rebuilt from the start values every step and each
/// color or size op multiplies them; rotation is rebuilt from the start
/// rotation turned by the angular velocity for the particle's age, and each
/// rotation op turns it further about the particle's facing axis.
pub(crate) fn run_ops<V: SimVec>(
    particles: &mut ParticleBuffer<V>,
    effect: &CompiledEffect,
    cx: &OpContext<'_, V>,
    scratch: &mut StepScratch<V>,
) {
    let mut lanes = particles.lanes();
    let count = lanes.age.len();
    scratch.normalized_age.clear();
    scratch
        .normalized_age
        .extend(lanes.age.iter().zip(lanes.lifetime).map(|(age, lifetime)| {
            if *lifetime > 0.0 {
                (age / lifetime).clamp(0.0, 1.0)
            } else {
                1.0
            }
        }));
    scratch.offset.clear();
    scratch.offset.resize(count, V::zero());
    let t = &scratch.normalized_age;
    let offset = &mut scratch.offset;
    let random = |i: usize| ParticleRandom::new(lanes.seed[i]);
    let dt = cx.dt;

    let ops = &effect.ops.ops;
    let mut color = lanes.color;
    let mut size = lanes.size;
    let mut rotation = lanes.rotation;
    if let Some(color) = color.as_deref_mut()
        && ops.iter().any(|op| matches!(op.op, Op::Color { .. }))
    {
        color.copy_from_slice(lanes.start_color);
    }
    if let Some(size) = size.as_deref_mut()
        && ops.iter().any(|op| matches!(op.op, Op::Size { .. }))
    {
        size.copy_from_slice(lanes.start_size);
    }
    if let Some(rotation) = rotation.as_deref_mut() {
        rotation.copy_from_slice(lanes.start_rotation);
        if let Some(spin) = lanes.angular_velocity {
            for ((rotation, spin), age) in rotation.iter_mut().zip(spin).zip(lanes.age.iter()) {
                *rotation = V::spun(*rotation, *spin, *age);
            }
        }
    }

    for op in ops {
        let channel = op.channel;
        match &op.op {
            Op::Gravity { acceleration } => {
                if let Some(value) = acceleration.as_constant() {
                    let dv = cx.world_vector(value) * dt;
                    for velocity in lanes.velocity.iter_mut() {
                        *velocity = *velocity + dv;
                    }
                } else {
                    for (i, (velocity, t)) in lanes.velocity.iter_mut().zip(t).enumerate() {
                        let value = acceleration.eval(*t, random(i), channel, cx.eval);
                        *velocity = *velocity + cx.world_vector(value) * dt;
                    }
                }
            }
            Op::Force { force, local } => {
                for (i, (velocity, t)) in lanes.velocity.iter_mut().zip(t).enumerate() {
                    let value = force.eval(*t, random(i), channel, cx.eval);
                    *velocity = *velocity + cx.spaced_vector(value, *local) * dt;
                }
            }
            Op::VelocityOffset { velocity, local } => {
                for (i, (offset, t)) in offset.iter_mut().zip(t).enumerate() {
                    let value = velocity.eval(*t, random(i), channel, cx.eval);
                    *offset = *offset + cx.spaced_vector(value, *local);
                }
            }
            Op::Noise {
                amplitude,
                frequency,
                octaves,
                scroll_speed,
            } => {
                let scroll = V::splat(cx.time * scroll_speed);
                let particles = lanes.velocity.iter_mut().zip(lanes.position.iter()).zip(t);
                for (i, ((velocity, position), t)) in particles.enumerate() {
                    let amplitude = amplitude.eval(*t, random(i), channel, cx.eval);
                    let point = *position * *frequency + scroll;
                    let push = V::curl_noise(point, *octaves) * (amplitude * dt);
                    *velocity = *velocity + push;
                }
            }
            Op::Drag { drag } => {
                for (i, (velocity, t)) in lanes.velocity.iter_mut().zip(t).enumerate() {
                    let drag = drag.eval(*t, random(i), channel, cx.eval);
                    let keep = (1.0 - drag * dt).clamp(0.0, 1.0);
                    *velocity = *velocity * keep;
                }
            }
            Op::LimitVelocity { max_speed, damping } => {
                for (i, (velocity, t)) in lanes.velocity.iter_mut().zip(t).enumerate() {
                    let limit = max_speed.eval(*t, random(i), channel, cx.eval).max(0.0);
                    let speed = velocity.length();
                    if speed > limit && speed > 0.0 {
                        let target = speed + (limit - speed) * damping;
                        *velocity = *velocity * (target / speed);
                    }
                }
            }
            Op::InheritCurrent { factor } => {
                // Local-space particles already move with the emitter.
                if !cx.frame.local {
                    for i in 0..count {
                        let factor = factor.eval(t[i], random(i), channel, cx.eval);
                        offset[i] = offset[i] + cx.emitter_velocity * finite(factor);
                    }
                }
            }
            Op::Color { color: value } => {
                if let Some(color) = color.as_deref_mut() {
                    for i in 0..count {
                        color[i] *= value.eval(t[i], random(i), channel, cx.eval);
                    }
                }
            }
            Op::Size { size: value } => {
                if let Some(size) = size.as_deref_mut() {
                    for i in 0..count {
                        size[i] *= value.eval(t[i], random(i), channel, cx.eval);
                    }
                }
            }
            Op::Rotation { rotation: value } => {
                if let Some(rotation) = rotation.as_deref_mut() {
                    for i in 0..count {
                        let angle = value.eval(t[i], random(i), channel, cx.eval);
                        rotation[i] = V::turned(rotation[i], angle);
                    }
                }
            }
            Op::TextureSheet { grid, frame, cycles } => {
                if let Some(cell) = lanes.frame.as_deref_mut() {
                    let frames = (grid.x.max(1) as u32).saturating_mul(grid.y.max(1) as u32);
                    for i in 0..count {
                        let progress = frame.eval(t[i], random(i), channel, cx.eval);
                        cell[i] = sheet_frame(progress, *cycles, frames) as f32;
                    }
                }
            }
        }
    }
}

/// Where a step reports its events: the events, and beside each the seed of
/// the particle it happened to (sub-emitters key their children on it).
pub(crate) type EventSink<'a, E> = Option<(&'a mut Vec<E>, &'a mut Vec<u32>)>;

/// Move every particle by `(velocity + offset) * dt`, then (with a collision
/// provider) raycast each swept segment in world space, bounce on contact
/// and report the hit.
pub(crate) fn integrate<V: SimVec, E: ParticleEvents>(
    particles: &mut ParticleBuffer<V>,
    offset: &[V],
    cx: &OpContext<'_, V>,
    collision: Option<(&dyn CollisionProvider, &CollisionConfig)>,
    mut events: EventSink<'_, E::Collision>,
) {
    let lanes = particles.lanes();
    let frame = cx.frame;
    for i in 0..lanes.position.len() {
        let previous = lanes.position[i];
        let shift = offset.get(i).copied().unwrap_or_else(V::zero);
        let current = previous + (lanes.velocity[i] + shift) * cx.dt;
        lanes.position[i] = current;
        let Some((provider, config)) = collision else {
            continue;
        };
        let from = frame.point_to_world(previous).to_vec3();
        let to = frame.point_to_world(current).to_vec3();
        let Some(hit) = provider.raycast(from, to, config.layers) else {
            continue;
        };
        if config.response {
            let (position, velocity) = bounce(
                &hit,
                frame.vector_to_world(lanes.velocity[i]).to_vec3().to_glam(),
                config,
            );
            lanes.position[i] = frame.point_from_world(V::from_vec3(position.to_script()));
            lanes.velocity[i] = frame.vector_from_world(V::from_vec3(velocity.to_script()));
            let lifetime_loss = config.lifetime_loss.clamp(0.0, 1.0);
            if lifetime_loss > 0.0 {
                // Ageing (not shortening the lifetime) keeps normalized age
                // moving forward and retires the particle on the usual rule.
                lanes.age[i] += lifetime_loss * lanes.lifetime[i];
            }
        }
        if let Some((events, seeds)) = events.as_mut() {
            events.push(E::collision(hit.position, hit.normal, hit.collided));
            seeds.push(lanes.seed[i]);
        }
    }
}

/// Retire every particle with `age >= lifetime`, reporting each in world
/// space when `deaths` is given.
pub(crate) fn kill_expired_in<V: SimVec, E: ParticleEvents>(
    particles: &mut ParticleBuffer<V>,
    frame: SimFrame<V>,
    mut deaths: EventSink<'_, E::Death>,
) {
    let mut i = 0;
    while i < particles.count() as usize {
        if particles.ages()[i] >= particles.lifetimes()[i] {
            if let Some((deaths, seeds)) = deaths.as_mut() {
                deaths.push(E::death(
                    frame.point_to_world(particles.positions()[i]).to_vec3(),
                    frame.vector_to_world(particles.velocities()[i]).to_vec3(),
                    particles.lifetimes()[i],
                ));
                seeds.push(particles.seeds()[i]);
            }
            particles.swap_remove(i as u32);
        } else {
            i += 1;
        }
    }
}
