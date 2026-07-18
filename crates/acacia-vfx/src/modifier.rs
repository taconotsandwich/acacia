//! Particle modifiers: per-frame mutations applied to a whole [`ParticleBuffer`].
//!
//! A modifier is a *data description* (not a trait object): the runtime
//! representation is the [`Modifier`] enum, and each variant processes the
//! entire buffer in a tight, monomorphized loop. This deliberately avoids
//! per-particle virtual dispatch, which would wreck cache performance.
//!
//! The simulation loop holds a list of [`Modifier`]s and calls
//! [`Modifier::apply`] on each in turn. The recommended ordering (see the
//! particle spec, section 7) is force/acceleration first, then velocity
//! shaping, then visual properties, then events; the built-in variants below
//! are listed in that order.
//!
//! # Lifetime-driven modifiers
//!
//! Modifiers keyed on normalized age compute `t = (age / lifetime).clamp(0, 1)`
//! and skip any particle whose `lifetime <= 0` (avoiding division by zero and
//! the resulting `NaN`). All iteration is bounded to the live range
//! `[0, count)`.

use glam::{UVec2, Vec4};

use crate::buffer::{ParticleBuffer, ParticleVec};
use crate::curve::{Curve, Gradient, Lerp};

/// Per-frame context passed to every [`Modifier::apply`] call.
#[derive(Debug, Clone, Copy)]
pub struct ModifierContext<V: ParticleVec> {
    /// Seconds elapsed since the previous simulation step.
    pub delta_time: f32,
    /// Total seconds the emitter has been alive (used for time-scrolling noise).
    pub elapsed: f32,
    /// World-space emitter position this frame.
    pub emitter_position: V,
    /// Emitter velocity this frame, derived from the transform delta.
    pub emitter_velocity: V,
}

/// How [`Modifier::InheritVelocity`] folds the emitter velocity into particles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InheritMode {
    /// Apply the inherited velocity once, at spawn time. Handled by the spawn
    /// unit, so [`Modifier::apply`] treats it as a no-op.
    Initial,
    /// Add a fraction of the current emitter velocity every frame.
    Current,
}

/// Particle events that can trigger a child (sub-)emitter.
///
/// Used only as a tag on [`Modifier::SubEmitterTrigger`]; the actual triggering
/// is wired up in the events unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubEmitterEvent {
    /// Fired when a particle is born.
    Birth,
    /// Fired when a particle dies (age reaches its lifetime).
    Death,
    /// Fired when a particle collides with the world.
    Collision,
}

/// The runtime, data-driven representation of a particle modifier.
///
/// An enum (rather than `Box<dyn ParticleModifier>`) is used on purpose: it
/// keeps each modifier's loop monomorphized and free of per-particle virtual
/// dispatch, and it makes the whole effect trivially `Clone`/serializable
/// later. Variants are ordered to match the recommended execution order.
#[derive(Debug, Clone, PartialEq)]
pub enum Modifier<V: ParticleVec + Lerp> {
    // --- 1. Force / acceleration ---
    /// Constant acceleration (e.g. gravity): `vel += acceleration * dt`.
    Gravity {
        /// Acceleration applied every second.
        acceleration: V,
    },
    /// Acceleration sampled over normalized lifetime: `vel += curve(t) * dt`.
    ForceOverLifetime {
        /// Acceleration curve keyed on `t = age / lifetime`.
        curve: Curve<V>,
    },

    // --- 2. Velocity shaping ---
    /// Velocity offset sampled over normalized lifetime: `vel += curve(t)`.
    VelocityOverLifetime {
        /// Velocity-offset curve keyed on `t = age / lifetime`.
        curve: Curve<V>,
    },
    /// Curl-noise turbulence: `vel += curl_noise(pos*freq + elapsed*scroll) *
    /// amplitude * dt`.
    Noise {
        /// Spatial frequency: larger values make the flow field finer-grained.
        frequency: f32,
        /// Peak velocity contribution per second.
        amplitude: f32,
        /// Number of fractal octaves summed into the noise (clamped `>= 1`).
        octaves: u32,
        /// Rate at which the field scrolls through the noise space over time.
        scroll_speed: f32,
    },
    /// Exponential-style velocity damping: `vel *= (1 - drag*dt).clamp(0, 1)`.
    LinearDrag {
        /// Drag coefficient (per second).
        drag: f32,
    },
    /// Clamp particle speed toward `max_speed`, easing in by `damping`.
    LimitVelocity {
        /// Maximum allowed speed.
        max_speed: f32,
        /// Blend factor in `[0, 1]` toward the clamped speed (`1` = hard clamp).
        damping: f32,
    },
    /// Add a fraction of the emitter velocity (see [`InheritMode`]).
    InheritVelocity {
        /// Fraction of the emitter velocity to inherit.
        factor: f32,
        /// Whether inheritance happens at spawn (`Initial`) or per-frame
        /// (`Current`).
        mode: InheritMode,
    },

    // --- 3. Visual properties ---
    /// Write per-particle color from a gradient keyed on normalized lifetime.
    ColorOverLifetime {
        /// RGBA gradient keyed on `t = age / lifetime`.
        gradient: Gradient<Vec4>,
    },
    /// Write per-particle size from a curve keyed on normalized lifetime.
    SizeOverLifetime {
        /// Size curve keyed on `t = age / lifetime`.
        curve: Curve<f32>,
    },
    /// Write per-particle rotation (radians) from a curve keyed on lifetime.
    RotationOverLifetime {
        /// Rotation curve keyed on `t = age / lifetime`.
        curve: Curve<f32>,
    },
    /// Advance a sprite-sheet frame index over the particle's lifetime.
    TextureSheetAnimation {
        /// Sprite sheet grid dimensions (`columns`, `rows`).
        grid: UVec2,
        /// Curve in `[0, 1]` describing playback progress over lifetime.
        frame_curve: Curve<f32>,
        /// How many times to loop the sheet across one lifetime.
        cycles: u32,
    },

    // --- 4. Events ---
    /// Trigger a child emitter on a particle event. Placeholder: [`apply`] is a
    /// no-op; real triggering is handled by the events unit.
    ///
    /// [`apply`]: Modifier::apply
    SubEmitterTrigger {
        /// Which particle event fires the child emitter.
        event: SubEmitterEvent,
    },
}

/// Compute normalized lifetime `t = (age / lifetime).clamp(0, 1)`, or `None`
/// when `lifetime <= 0` (so callers can skip the particle and avoid `NaN`).
#[inline]
fn normalized_age(age: f32, lifetime: f32) -> Option<f32> {
    if lifetime > 0.0 {
        Some((age / lifetime).clamp(0.0, 1.0))
    } else {
        None
    }
}

impl<V: ParticleVec + Lerp> Modifier<V> {
    /// Apply this modifier to every live particle in `buffer`.
    ///
    /// The whole-buffer loop is monomorphized per variant and per vector type.
    /// Lifetime-driven variants skip particles with non-positive lifetime.
    pub fn apply(&self, buffer: &mut ParticleBuffer<V>, ctx: &ModifierContext<V>) {
        match self {
            Modifier::Gravity { acceleration } => {
                let dv = *acceleration * ctx.delta_time;
                for vel in buffer.velocities_mut() {
                    *vel = *vel + dv;
                }
            }

            Modifier::ForceOverLifetime { curve } => {
                let dt = ctx.delta_time;
                // Borrow ages immutably first, then velocities mutably; do it
                // by index to keep both live ranges aligned without aliasing.
                let count = buffer.count() as usize;
                for i in 0..count {
                    let t = match normalized_age(buffer.ages()[i], buffer.lifetimes()[i]) {
                        Some(t) => t,
                        None => continue,
                    };
                    let acc = curve.sample(t) * dt;
                    let vel = &mut buffer.velocities_mut()[i];
                    *vel = *vel + acc;
                }
            }

            Modifier::VelocityOverLifetime { curve } => {
                let count = buffer.count() as usize;
                for i in 0..count {
                    let t = match normalized_age(buffer.ages()[i], buffer.lifetimes()[i]) {
                        Some(t) => t,
                        None => continue,
                    };
                    let offset = curve.sample(t);
                    let vel = &mut buffer.velocities_mut()[i];
                    *vel = *vel + offset;
                }
            }

            Modifier::Noise {
                frequency,
                amplitude,
                octaves,
                scroll_speed,
            } => {
                let dt = ctx.delta_time;
                // Scroll term is uniform across particles this frame.
                let scroll = ctx.elapsed * *scroll_speed;
                let count = buffer.count() as usize;
                for i in 0..count {
                    let pos = buffer.positions()[i];
                    // sample_point = pos * frequency + scroll, broadcasting the
                    // scalar time-scroll offset to every component.
                    let sample_point = pos * *frequency + V::splat(scroll);
                    let n = V::curl_noise(sample_point, *octaves);
                    let dv = n * (*amplitude * dt);
                    let vel = &mut buffer.velocities_mut()[i];
                    *vel = *vel + dv;
                }
            }

            Modifier::LinearDrag { drag } => {
                let factor = (1.0 - *drag * ctx.delta_time).clamp(0.0, 1.0);
                for vel in buffer.velocities_mut() {
                    *vel = *vel * factor;
                }
            }

            Modifier::LimitVelocity { max_speed, damping } => {
                let max_speed = *max_speed;
                let damping = damping.clamp(0.0, 1.0);
                for vel in buffer.velocities_mut() {
                    let speed = vel.length();
                    if speed > max_speed && speed > 0.0 {
                        // Target speed eases from current `speed` toward
                        // `max_speed` by `damping` (1 = hard clamp).
                        let target = speed + (max_speed - speed) * damping;
                        let scale = target / speed;
                        *vel = *vel * scale;
                    }
                }
            }

            Modifier::InheritVelocity { factor, mode } => match mode {
                // `Initial` is applied once at spawn time by the spawn unit;
                // nothing to do here every frame.
                InheritMode::Initial => {}
                InheritMode::Current => {
                    let dv = ctx.emitter_velocity * *factor;
                    for vel in buffer.velocities_mut() {
                        *vel = *vel + dv;
                    }
                }
            },

            Modifier::ColorOverLifetime { gradient } => {
                buffer.enable_color();
                let count = buffer.count() as usize;
                for i in 0..count {
                    let t = match normalized_age(buffer.ages()[i], buffer.lifetimes()[i]) {
                        Some(t) => t,
                        None => continue,
                    };
                    let color = gradient.sample(t);
                    // Safe: just enabled above.
                    if let Some(colors) = buffer.colors_mut() {
                        colors[i] = color;
                    }
                }
            }

            Modifier::SizeOverLifetime { curve } => {
                buffer.enable_size();
                let count = buffer.count() as usize;
                for i in 0..count {
                    let t = match normalized_age(buffer.ages()[i], buffer.lifetimes()[i]) {
                        Some(t) => t,
                        None => continue,
                    };
                    let size = curve.sample(t);
                    if let Some(sizes) = buffer.sizes_mut() {
                        sizes[i] = size;
                    }
                }
            }

            Modifier::RotationOverLifetime { curve } => {
                // We *set* rotation = curve(t) (absolute angle over lifetime)
                // rather than integrating an angular velocity. This makes the
                // curve directly author the visible orientation and keeps the
                // modifier idempotent for a given age.
                buffer.enable_rotation();
                let count = buffer.count() as usize;
                for i in 0..count {
                    let t = match normalized_age(buffer.ages()[i], buffer.lifetimes()[i]) {
                        Some(t) => t,
                        None => continue,
                    };
                    let rot = curve.sample(t);
                    if let Some(rotations) = buffer.rotations_mut() {
                        rotations[i] = rot;
                    }
                }
            }

            Modifier::TextureSheetAnimation {
                grid,
                frame_curve,
                cycles,
            } => {
                // Frame index is stored in custom_data slot [0]; slots [1..4]
                // are reserved for future per-particle animation state.
                buffer.enable_custom_data();
                // `grid` is deserialized asset data; a hostile/huge grid would
                // overflow an unchecked `x * y` (panic in debug, wrap in
                // release). Saturate, then floor at 1 so the frame math below
                // never divides by / clamps against zero.
                let frame_count = grid.x.saturating_mul(grid.y).max(1);
                let cycles = (*cycles).max(1);
                let count = buffer.count() as usize;
                for i in 0..count {
                    let t = match normalized_age(buffer.ages()[i], buffer.lifetimes()[i]) {
                        Some(t) => t,
                        None => continue,
                    };
                    // Playback progress, looped `cycles` times across lifetime.
                    // `raw` is the curve value scaled into `[0, cycles]`. Taking
                    // `.fract()` directly would wrap every whole-number product
                    // (including the end-of-life value `cycles`) back to 0, so
                    // the final sheet cell would never be shown. Instead, only
                    // the very end (`raw >= cycles`) snaps to the last frame
                    // (progress = 1.0); interior cycle boundaries still wrap via
                    // `.fract()`.
                    let raw = frame_curve.sample(t).clamp(0.0, 1.0) * cycles as f32;
                    let progress = if raw >= cycles as f32 {
                        1.0
                    } else {
                        raw.fract()
                    };
                    // Map [0, 1] progress to a frame in [0, frame_count).
                    let frame = ((progress * frame_count as f32) as u32).min(frame_count - 1);
                    if let Some(data) = buffer.custom_data_mut() {
                        data[i][0] = frame as f32;
                    }
                }
            }

            // Placeholder: triggering is handled by the events unit.
            Modifier::SubEmitterTrigger { .. } => {}
        }
    }
}

#[cfg(test)]
mod tests;
