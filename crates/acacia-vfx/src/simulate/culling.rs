use crate::compiled::CompiledEffect;
use crate::compiled::ops::Op;
use crate::emitter::core::EmitterCore;
use crate::events::kit::ParticleEvents;
use crate::space::SimVec;

/// Radius of an emitter's bounding sphere: the distance from the emitter's
/// world position to its farthest live particle.
///
/// Zero for an emitter with no live particles, which reduces the visibility
/// test to a point test on the emitter itself. Local-space particles are
/// measured from the emitter origin they are stored relative to. `f32::max`
/// drops `NaN`, so a particle whose position went non-finite cannot poison
/// the radius.
pub(super) fn emitter_bounding_radius<V: SimVec, E: ParticleEvents>(core: &EmitterCore<V, E>, world_pos: V) -> f32 {
    let origin = if core.local { V::zero() } else { world_pos };
    core.particles
        .positions()
        .iter()
        // `ParticleVec` has no `Sub`; negate-and-add is how the simulation
        // takes vector differences too.
        .map(|position| (*position + origin * -1.0).length())
        .fold(0.0, f32::max)
}

/// A conservative radius around a GPU emitter that every particle of
/// `effect` stays within, for frustum culling an emitter whose particle
/// positions live in device memory.
///
/// The shape extent plus the farthest a particle can travel at its top speed
/// under its gravity over its longest life. Any op that can push a particle
/// further than that (forces, velocity offsets, noise, inherited velocity)
/// makes the bound unbounded, so such an emitter is never culled. World-space
/// particles left behind by a moving emitter can fall outside the bound.
pub(super) fn gpu_effect_bound_radius(effect: &CompiledEffect) -> f32 {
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
            Op::Force { .. } | Op::VelocityOffset { .. } | Op::Noise { .. } | Op::InheritCurrent { .. } => {
                return f32::INFINITY;
            }
            _ => {}
        }
    }
    let (Some(speed), Some(life)) = (effect.initial.speed.max_abs(&effect.luts), effect.max_lifetime) else {
        return f32::INFINITY;
    };
    let radius = shape.abs() + speed * life + 0.5 * gravity * life * life;
    if radius.is_finite() { radius } else { f32::INFINITY }
}
