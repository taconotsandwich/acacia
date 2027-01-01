use acacia_core::{Vector2Int, Vector3, Vector4};

use crate::effect::{InheritModeDesc, ModifierDesc, SimulationSpace};
use crate::parameters::ParameterDecl;
use crate::random::channel;

use super::lut::LutAtlas;
use super::values::{CompiledColor, CompiledValue};

// ---------------------------------------------------------------------------
// Compiled modifiers
// ---------------------------------------------------------------------------

/// One modifier lowered for the executor.
///
/// Velocity ops (`Gravity`, `Force`, `Noise`, `Drag`, `LimitVelocity`) change
/// the stored velocity in authored order. Offset ops (`VelocityOffset`,
/// `InheritCurrent`) add to the step's motion without touching the velocity.
/// Visual ops multiply (color, size) or add to (rotation) the particle's start
/// values, so their relative order never matters.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Op {
    Gravity {
        acceleration: CompiledValue<Vector3>,
    },
    Force {
        force: CompiledValue<Vector3>,
        local: bool,
    },
    VelocityOffset {
        velocity: CompiledValue<Vector3>,
        local: bool,
    },
    Noise {
        amplitude: CompiledValue<f32>,
        frequency: f32,
        octaves: u32,
        scroll_speed: f32,
    },
    Drag {
        drag: CompiledValue<f32>,
    },
    LimitVelocity {
        max_speed: CompiledValue<f32>,
        damping: f32,
    },
    InheritCurrent {
        factor: CompiledValue<f32>,
    },
    Color {
        color: CompiledColor,
    },
    Size {
        size: CompiledValue<f32>,
    },
    Rotation {
        rotation: CompiledValue<f32>,
    },
    TextureSheet {
        grid: Vector2Int,
        frame: CompiledValue<f32>,
        cycles: u32,
    },
}

/// An [`Op`] and the random channel its per-particle draws use (the authored
/// modifier's index, so moving a modifier does not reshuffle the others).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CompiledOp {
    pub op: Op,
    pub channel: u32,
}

/// The modifiers of an effect, split by when they run.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct CompiledOps {
    /// Per-step ops, in authored order.
    pub ops: Vec<CompiledOp>,
    /// `InheritVelocity` in `Initial` mode: factors applied once at spawn.
    pub inherit_initial: Vec<(CompiledValue<f32>, u32)>,
}

fn finite_or(value: f32, fallback: f32) -> f32 {
    if value.is_finite() { value } else { fallback }
}

impl CompiledOps {
    pub(crate) fn compile(modifiers: &[ModifierDesc], luts: &mut LutAtlas, params: &[ParameterDecl]) -> Self {
        let mut out = Self::default();
        for (index, modifier) in modifiers.iter().enumerate() {
            let channel = channel::modifier(index);
            let op = match modifier {
                ModifierDesc::Gravity(m) => Op::Gravity {
                    acceleration: CompiledValue::compile(&m.acceleration, luts, params, Vector3::ZERO),
                },
                ModifierDesc::ForceOverLifetime(m) => Op::Force {
                    force: CompiledValue::compile(&m.force, luts, params, Vector3::ZERO),
                    local: m.space == SimulationSpace::Local,
                },
                ModifierDesc::VelocityOverLifetime(m) => Op::VelocityOffset {
                    velocity: CompiledValue::compile(&m.velocity, luts, params, Vector3::ZERO),
                    local: m.space == SimulationSpace::Local,
                },
                ModifierDesc::Noise(m) => Op::Noise {
                    amplitude: CompiledValue::compile(&m.amplitude, luts, params, 0.0),
                    frequency: finite_or(m.frequency, 0.0),
                    octaves: m.octaves.clamp(1, 8),
                    scroll_speed: finite_or(m.scroll_speed, 0.0),
                },
                ModifierDesc::LinearDrag(m) => Op::Drag {
                    drag: CompiledValue::compile(&m.drag, luts, params, 0.0),
                },
                ModifierDesc::LimitVelocity(m) => Op::LimitVelocity {
                    max_speed: CompiledValue::compile(&m.max_speed, luts, params, f32::INFINITY),
                    damping: finite_or(m.damping, 1.0).clamp(0.0, 1.0),
                },
                ModifierDesc::InheritVelocity(m) => {
                    let factor = CompiledValue::compile(&m.factor, luts, params, 0.0);
                    if m.mode == InheritModeDesc::Current {
                        Op::InheritCurrent { factor }
                    } else {
                        out.inherit_initial.push((factor, channel));
                        continue;
                    }
                }
                ModifierDesc::ColorOverLifetime(m) => Op::Color {
                    color: CompiledColor::compile(&m.color, luts, params, Vector4::ONE),
                },
                ModifierDesc::SizeOverLifetime(m) => Op::Size {
                    size: CompiledValue::compile(&m.size, luts, params, 1.0),
                },
                ModifierDesc::RotationOverLifetime(m) => Op::Rotation {
                    rotation: CompiledValue::compile(&m.rotation, luts, params, 0.0),
                },
                ModifierDesc::TextureSheetAnimation(m) => Op::TextureSheet {
                    grid: m.grid.max(Vector2Int::ONE),
                    frame: CompiledValue::compile(&m.frame, luts, params, 0.0),
                    cycles: m.cycles.max(1),
                },
            };
            out.ops.push(CompiledOp { op, channel });
        }
        out
    }

    /// Whether any op of the given kind is present.
    pub(crate) fn any(&self, mut predicate: impl FnMut(&Op) -> bool) -> bool {
        self.ops.iter().any(|op| predicate(&op.op))
    }
}

/// The sprite-sheet cell for playback `progress` (the frame value, `0..=1`)
/// looped `cycles` times over a sheet of `frames` cells.
///
/// Only the very end of playback snaps to the last cell: interior cycle
/// boundaries wrap, so the final cell of every loop is shown.
pub(crate) fn sheet_frame(progress: f32, cycles: u32, frames: u32) -> u32 {
    let frames = frames.max(1);
    let cycles = cycles.max(1) as f32;
    let raw = finite_or(progress, 0.0).clamp(0.0, 1.0) * cycles;
    let progress = if raw >= cycles { 1.0 } else { raw.fract() };
    ((progress * frames as f32) as u32).min(frames - 1)
}
