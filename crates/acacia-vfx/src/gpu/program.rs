//! The compiled effect, encoded for the GPU kernels.
//!
//! [`GpuProgram`] carries one [`CompiledEffect`] (its values, its ops in
//! authored order, its shape) plus an instance's resolved parameters, laid out
//! exactly like `GpuProgram` in `shaders/vfx/particle_common.wgsl`. The
//! kernels interpret it, so one set of pipelines runs every effect. The
//! effect's curves go to the GPU separately, as the rows of an `Rgba32Float`
//! texture ([`lut_texels`]).
//!
//! [`GpuStep`] and [`SpawnRecord`] describe one simulation step and its spawn
//! batches; [`GpuDrawEmitter`] and [`GpuSortKeys`] feed the draw and the sort.

use acacia_core::Vector4;
use bytemuck::{Pod, Zeroable};
use glam::{Quat, Vec3};

use crate::compiled::CompiledEffect;
use crate::compiled::lut::LUT_WIDTH;
use crate::compiled::ops::Op;
use crate::compiled::shape::{CompiledShape, ShapeForm};
use crate::compiled::values::{CompiledColor, CompiledValue};
use crate::effect::{EmitFrom, SortMode};
use crate::value::ValueType;

/// Values one program holds (`MAX_VALUES`).
pub(crate) const MAX_VALUES: usize = 64;
/// Ops one program holds (`MAX_OPS`).
pub(crate) const MAX_OPS: usize = 32;
/// Parameters one program holds (`MAX_PARAMETERS`).
pub(crate) const MAX_PARAMETERS: usize = 32;
/// `Initial`-mode inherit-velocity factors one program holds (`MAX_INHERIT`).
pub(crate) const MAX_INHERIT: usize = 8;

const VALUE_CONSTANT: u32 = 0;
const VALUE_RANGE: u32 = 1;
const VALUE_CURVE: u32 = 2;
const VALUE_RANGE_CURVE: u32 = 3;
const VALUE_PARAMETER: u32 = 4;
const VALUE_GRADIENT: u32 = 5;
const VALUE_TWO_GRADIENTS: u32 = 6;
const VALUE_RANDOM_COLOR: u32 = 7;
const VALUE_COLOR_PARAMETER: u32 = 8;

const OP_GRAVITY: u32 = 0;
const OP_FORCE: u32 = 1;
const OP_VELOCITY_OFFSET: u32 = 2;
const OP_NOISE: u32 = 3;
const OP_DRAG: u32 = 4;
const OP_LIMIT_VELOCITY: u32 = 5;
const OP_INHERIT_CURRENT: u32 = 6;
const OP_COLOR: u32 = 7;
const OP_SIZE: u32 = 8;
const OP_ROTATION: u32 = 9;
const OP_TEXTURE_SHEET: u32 = 10;
const OP_LOCAL: u32 = 1;
/// The largest setting packed above an op word's low byte.
const MAX_PACKED: u32 = 0x00ff_ffff;

const SHAPE_POINT: u32 = 0;
const SHAPE_SPHERE: u32 = 1;
const SHAPE_HEMISPHERE: u32 = 2;
const SHAPE_CONE: u32 = 3;
const SHAPE_BOX: u32 = 4;
const SHAPE_MESH_SURFACE: u32 = 5;
const SHAPE_CIRCLE: u32 = 6;
const SHAPE_EDGE: u32 = 7;
const SHAPE_RECTANGLE: u32 = 8;

const EMIT_FROM_VOLUME: u32 = 0;
const EMIT_FROM_SHELL: u32 = 1;
const EMIT_FROM_EDGE: u32 = 2;

pub(crate) const PROGRAM_LOCAL: u32 = 1;
pub(crate) const PROGRAM_HAS_COLOR_OP: u32 = 2;
pub(crate) const PROGRAM_HAS_SIZE_OP: u32 = 4;
pub(crate) const PROGRAM_TRAIL: u32 = 8;
pub(crate) const PROGRAM_FIRES_BIRTH: u32 = 16;
pub(crate) const PROGRAM_FIRES_DEATH: u32 = 32;
pub(crate) const PROGRAM_FIRES_COLLISION: u32 = 64;
/// The emitter is 2D: its shapes, noise and forces stay in the XY plane.
pub(crate) const PROGRAM_PLANAR: u32 = 128;

/// Step flag: trail samples are taken on a timer.
pub(crate) const STEP_TRAIL_TIMED: u32 = 1;
/// Step flag: record sub-emitter trigger events.
pub(crate) const STEP_CAPTURE: u32 = 2;

pub(crate) const SPAWN_HAS_POSITION: u32 = 1;
pub(crate) const SPAWN_HAS_VELOCITY: u32 = 2;
pub(crate) const SPAWN_HAS_LIFETIME: u32 = 4;
pub(crate) const SPAWN_HAS_SIZE: u32 = 8;
pub(crate) const SPAWN_HAS_ROTATION: u32 = 16;
pub(crate) const SPAWN_HAS_ANGULAR_VELOCITY: u32 = 32;
pub(crate) const SPAWN_HAS_COLOR: u32 = 64;
pub(crate) const SPAWN_SHAPE_OFFSET: u32 = 128;
pub(crate) const SPAWN_HAS_CUSTOM_DATA: u32 = 256;

/// One compiled value (`GpuValue`, 48 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub(crate) struct GpuValue {
    /// kind | components << 8 | per_component << 16, first curve row,
    /// second curve row or parameter slot, multiplier bits.
    pub head: [u32; 4],
    pub a: [f32; 4],
    pub b: [f32; 4],
}

/// One op (`GpuOp`, 32 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub(crate) struct GpuOp {
    /// kind | setting << 8, random channel, value index,
    /// OP_LOCAL | setting << 8.
    pub head: [u32; 4],
    pub f: [f32; 4],
}

/// The shape and its options (`GpuShape`, 96 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub(crate) struct GpuShape {
    /// form, emit_from, placed, mesh triangle count.
    pub head: [u32; 4],
    pub size: [f32; 4],
    /// arc, randomize, spherize, 2D placement angle.
    pub options: [f32; 4],
    pub rotation: [f32; 4],
    pub offset: [f32; 4],
    pub scale: [f32; 4],
}

/// One effect plus an instance's parameters (`GpuProgram`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct GpuProgram {
    /// lifetime, speed, size, rotation value indices.
    pub initial: [u32; 4],
    /// angular velocity, color value indices, op count, inherit count.
    pub counts: [u32; 4],
    /// PROGRAM_* flags, trail width value index.
    pub flags: [u32; 4],
    pub shape: GpuShape,
    /// value index, random channel of each `Initial` inherit factor.
    pub inherit: [[u32; 4]; MAX_INHERIT],
    pub ops: [GpuOp; MAX_OPS],
    pub values: [GpuValue; MAX_VALUES],
    pub parameters: [[f32; 4]; MAX_PARAMETERS],
}

const _: () = assert!(std::mem::size_of::<GpuValue>() == 48);
const _: () = assert!(std::mem::size_of::<GpuOp>() == 32);
const _: () = assert!(std::mem::size_of::<GpuShape>() == 96);
const _: () = assert!(std::mem::size_of::<GpuProgram>() == 4880);

/// One simulation step (`GpuStep`, 112 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub(crate) struct GpuStep {
    /// dt, playback time, trail residual, trail interval.
    pub time: [f32; 4],
    /// capacity, particles to spawn, first spawn record, record count.
    pub spawn: [u32; 4],
    /// emitter seed, trail shift, STEP_* flags, indices per particle draw.
    pub misc: [u32; 4],
    pub emitter_position: [f32; 4],
    pub emitter_rotation: [f32; 4],
    pub emitter_velocity: [f32; 4],
    /// The most live particles a spawn admits up to (`0`: the capacity).
    pub limits: [u32; 4],
}

const _: () = assert!(std::mem::size_of::<GpuStep>() == 112);

/// One spawn batch (`SpawnRecord`, 128 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub(crate) struct SpawnRecord {
    /// first spawn (prefix), count, SPAWN_* flags, unused.
    pub head: [u32; 4],
    /// progress, lifetime, size, unused.
    pub values: [f32; 4],
    /// The start rotation, in the particle's rotation lanes.
    pub rotation: [f32; 4],
    /// The angular velocity, in the particle's angular-velocity lanes.
    pub angular_velocity: [f32; 4],
    pub position: [f32; 4],
    pub velocity: [f32; 4],
    pub color: [f32; 4],
    pub custom_data: [f32; 4],
}

const _: () = assert!(std::mem::size_of::<SpawnRecord>() == 128);

/// One GPU emitter's draw state (`DrawEmitter` in `draw_gpu.wgsl`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub(crate) struct GpuDrawEmitter {
    /// Emitter world position; `w` = 1 for particles stored in its frame.
    pub position: [f32; 4],
    pub rotation: [f32; 4],
    /// Texture-sheet columns and rows (0 = the whole texture).
    pub sheet: [u32; 4],
}

const _: () = assert!(std::mem::size_of::<GpuDrawEmitter>() == 48);

/// An emitter's sort keys (`SortKeys` in `particle_sort.wgsl`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub(crate) struct GpuSortKeys {
    /// The sorted entry count, the SORT_* mode, then zeros.
    pub info: [u32; 4],
    pub camera: [f32; 4],
    pub emitter_position: [f32; 4],
    pub emitter_rotation: [f32; 4],
}

const _: () = assert!(std::mem::size_of::<GpuSortKeys>() == 64);

/// One device particle (`Particle` in `particle_common.wgsl`, 144 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub(crate) struct GpuParticle {
    pub position: [f32; 3],
    pub age: f32,
    pub velocity: [f32; 3],
    pub lifetime: f32,
    pub color: [f32; 4],
    pub start_color: [f32; 4],
    /// A unit quaternion in 3D; the angle, then zeros, in 2D.
    pub rotation: [f32; 4],
    pub start_rotation: [f32; 4],
    /// Radians per second about each axis in 3D; the rate, then zeros, in
    /// 2D.
    pub angular_velocity: [f32; 3],
    pub size: f32,
    pub custom_data: [f32; 4],
    pub start_size: f32,
    /// The texture-sheet cell.
    pub frame: f32,
    pub seed: u32,
    /// 1 (`PARTICLE_ALIVE` in the kernels) while the slot holds a live
    /// particle.
    pub flags: u32,
}

const _: () = assert!(std::mem::size_of::<GpuParticle>() == 144);

/// Bytes per device particle.
pub(crate) const PARTICLE_STRIDE: u64 = std::mem::size_of::<GpuParticle>() as u64;
/// Header words of `dead_indices` (`DEAD_LIST_BASE`): the free count and
/// the particles spawned so far.
pub(crate) const DEAD_LIST_BASE: u64 = 2;
/// Bytes of a `DrawIndexedIndirect` argument block.
pub(crate) const INDIRECT_ARGS_SIZE: u64 = 20;
/// Trigger kinds an events buffer counts (`EVENT_BIRTH` ..= `EVENT_COLLISION`).
pub(crate) const EVENT_KINDS: u64 = 3;
/// The events buffer word holding its per-kind capacity (`EVENT_CAPACITY`).
pub(crate) const EVENT_CAPACITY: u64 = 3;
/// Header words before the first event (`EVENT_BASE`).
pub(crate) const EVENT_BASE: u64 = 4;
/// Words per recorded event (`EVENT_WORDS`).
pub(crate) const EVENT_WORDS: u64 = 8;

/// The `SORT_*` mode of a sorted effect, or `None` when it draws unsorted.
pub(crate) fn sort_mode(sort: SortMode) -> Option<u32> {
    match sort {
        SortMode::ByDistance => Some(0),
        SortMode::OldestFirst => Some(1),
        SortMode::YoungestFirst => Some(2),
        _ => None,
    }
}

/// Why an effect does not fit a [`GpuProgram`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProgramOverflow {
    /// More distinct values than [`MAX_VALUES`].
    Values,
    /// More modifiers than [`MAX_OPS`].
    Ops,
    /// More parameters than [`MAX_PARAMETERS`].
    Parameters,
    /// More `Initial` inherit-velocity modifiers than [`MAX_INHERIT`].
    Inherit,
}

impl std::fmt::Display for ProgramOverflow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (what, limit) = match self {
            Self::Values => ("values", MAX_VALUES),
            Self::Ops => ("modifiers", MAX_OPS),
            Self::Parameters => ("parameters", MAX_PARAMETERS),
            Self::Inherit => ("initial inherit-velocity modifiers", MAX_INHERIT),
        };
        write!(f, "the GPU backend runs at most {limit} {what} per effect")
    }
}

/// How a program is encoded besides the effect itself.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct ProgramRole {
    /// A released sub-emitter: world space and no sub-emitters of its own.
    pub child: bool,
    /// Played by a 2D emitter (`PROGRAM_PLANAR`).
    pub planar: bool,
}

struct Encoder {
    values: Vec<GpuValue>,
    overflow: Option<ProgramOverflow>,
}

impl Encoder {
    fn push(&mut self, value: GpuValue) -> u32 {
        if self.values.len() >= MAX_VALUES {
            self.overflow.get_or_insert(ProgramOverflow::Values);
            return 0;
        }
        self.values.push(value);
        (self.values.len() - 1) as u32
    }

    fn value<T: ValueType>(&mut self, value: &CompiledValue<T>) -> u32 {
        let components = T::COMPONENTS as u32;
        let head = |kind: u32, per_component: bool, y: u32, z: u32, multiplier: f32| {
            [
                kind | components << 8 | u32::from(per_component) << 16,
                y,
                z,
                multiplier.to_bits(),
            ]
        };
        let encoded = match *value {
            CompiledValue::Constant(value) => GpuValue {
                head: head(VALUE_CONSTANT, false, 0, 0, 1.0),
                a: value.to_array(),
                b: [0.0; 4],
            },
            CompiledValue::Range {
                min,
                max,
                per_component,
            } => GpuValue {
                head: head(VALUE_RANGE, per_component, 0, 0, 1.0),
                a: min.to_array(),
                b: max.to_array(),
            },
            CompiledValue::Curve { row, multiplier } => GpuValue {
                head: head(VALUE_CURVE, false, row, 0, multiplier),
                ..GpuValue::default()
            },
            CompiledValue::RangeCurve {
                min_row,
                max_row,
                multiplier,
                per_component,
            } => GpuValue {
                head: head(VALUE_RANGE_CURVE, per_component, min_row, max_row, multiplier),
                ..GpuValue::default()
            },
            CompiledValue::Parameter { slot, multiplier } => GpuValue {
                head: head(VALUE_PARAMETER, false, 0, slot, multiplier),
                ..GpuValue::default()
            },
        };
        self.push(encoded)
    }

    fn color(&mut self, color: &CompiledColor) -> u32 {
        let head = |kind: u32, per_component: bool, y: u32, z: u32, multiplier: f32| {
            [
                kind | 4 << 8 | u32::from(per_component) << 16,
                y,
                z,
                multiplier.to_bits(),
            ]
        };
        let encoded = match *color {
            CompiledColor::Constant(color) => GpuValue {
                head: head(VALUE_CONSTANT, false, 0, 0, 1.0),
                a: color.to_array(),
                b: [0.0; 4],
            },
            CompiledColor::Range {
                min,
                max,
                per_component,
            } => GpuValue {
                head: head(VALUE_RANGE, per_component, 0, 0, 1.0),
                a: min.to_array(),
                b: max.to_array(),
            },
            CompiledColor::Gradient { row } => GpuValue {
                head: head(VALUE_GRADIENT, false, row, 0, 1.0),
                ..GpuValue::default()
            },
            CompiledColor::TwoGradients { min_row, max_row } => GpuValue {
                head: head(VALUE_TWO_GRADIENTS, false, min_row, max_row, 1.0),
                ..GpuValue::default()
            },
            CompiledColor::RandomColor { row } => GpuValue {
                head: head(VALUE_RANDOM_COLOR, false, row, 0, 1.0),
                ..GpuValue::default()
            },
            CompiledColor::Parameter { slot, intensity } => GpuValue {
                head: head(VALUE_COLOR_PARAMETER, false, 0, slot, intensity),
                ..GpuValue::default()
            },
        };
        self.push(encoded)
    }
}

fn shape(shape: &CompiledShape) -> GpuShape {
    let (form, size) = match shape.form {
        ShapeForm::Sphere { radius } => (SHAPE_SPHERE, [radius, 0.0, 0.0, 0.0]),
        ShapeForm::Hemisphere { radius } => (SHAPE_HEMISPHERE, [radius, 0.0, 0.0, 0.0]),
        ShapeForm::Cone { angle, radius } => (SHAPE_CONE, [angle, radius, 0.0, 0.0]),
        ShapeForm::Box { half_extents } => (SHAPE_BOX, half_extents.extend(0.0).to_array()),
        ShapeForm::MeshSurface => (SHAPE_MESH_SURFACE, [0.0; 4]),
        ShapeForm::Circle { radius } => (SHAPE_CIRCLE, [radius, 0.0, 0.0, 0.0]),
        ShapeForm::Edge { length } => (SHAPE_EDGE, [length, 0.0, 0.0, 0.0]),
        ShapeForm::Rectangle { half_extents } => (SHAPE_RECTANGLE, [half_extents.x, half_extents.y, 0.0, 0.0]),
        ShapeForm::Point => (SHAPE_POINT, [0.0; 4]),
    };
    let emit_from = match shape.emit_from {
        EmitFrom::Volume => EMIT_FROM_VOLUME,
        EmitFrom::Shell => EMIT_FROM_SHELL,
        _ => EMIT_FROM_EDGE,
    };
    GpuShape {
        head: [form, emit_from, u32::from(shape.placed), 0],
        size,
        options: [shape.arc, shape.randomize, shape.spherize, shape.rotation_2d],
        rotation: shape.rotation.to_array(),
        offset: shape.offset.extend(0.0).to_array(),
        scale: shape.scale.extend(0.0).to_array(),
    }
}

impl GpuProgram {
    /// Encode `effect` with an instance's resolved `parameters` (declaration
    /// order). `mesh_triangles` is the triangle count of a `MeshSurface`
    /// shape's resolved mesh (zero spawns at the origin, as on the CPU).
    pub(crate) fn encode(
        effect: &CompiledEffect,
        parameters: &[Vector4],
        mesh_triangles: u32,
        role: ProgramRole,
    ) -> Result<Self, ProgramOverflow> {
        let mut program = Self::zeroed();
        let mut encoder = Encoder {
            values: Vec::new(),
            overflow: None,
        };
        let initial = &effect.initial;
        program.initial = [
            encoder.value(&initial.lifetime),
            encoder.value(&initial.speed),
            encoder.value(&initial.size),
            encoder.value(&initial.rotation),
        ];
        program.counts[0] = encoder.value(&initial.angular_velocity);
        program.counts[1] = encoder.color(&initial.color);

        let inherit = &effect.ops.inherit_initial;
        if inherit.len() > MAX_INHERIT {
            return Err(ProgramOverflow::Inherit);
        }
        for (slot, (factor, channel)) in program.inherit.iter_mut().zip(inherit) {
            *slot = [encoder.value(factor), *channel, 0, 0];
        }
        program.counts[3] = inherit.len() as u32;

        let ops = &effect.ops.ops;
        if ops.len() > MAX_OPS {
            return Err(ProgramOverflow::Ops);
        }
        let mut flags = 0;
        for (slot, compiled) in program.ops.iter_mut().zip(ops) {
            let channel = compiled.channel;
            *slot = match &compiled.op {
                Op::Gravity { acceleration } => GpuOp {
                    head: [OP_GRAVITY, channel, encoder.value(acceleration), 0],
                    f: [0.0; 4],
                },
                Op::Force { force, local } => GpuOp {
                    head: [OP_FORCE, channel, encoder.value(force), local_flag(*local)],
                    f: [0.0; 4],
                },
                Op::VelocityOffset { velocity, local } => GpuOp {
                    head: [OP_VELOCITY_OFFSET, channel, encoder.value(velocity), local_flag(*local)],
                    f: [0.0; 4],
                },
                Op::Noise {
                    amplitude,
                    frequency,
                    octaves,
                    scroll_speed,
                } => GpuOp {
                    head: [
                        OP_NOISE,
                        channel,
                        encoder.value(amplitude),
                        (*octaves).min(MAX_PACKED) << 8,
                    ],
                    f: [*frequency, *scroll_speed, 0.0, 0.0],
                },
                Op::Drag { drag } => GpuOp {
                    head: [OP_DRAG, channel, encoder.value(drag), 0],
                    f: [0.0; 4],
                },
                Op::LimitVelocity { max_speed, damping } => GpuOp {
                    head: [OP_LIMIT_VELOCITY, channel, encoder.value(max_speed), 0],
                    f: [*damping, 0.0, 0.0, 0.0],
                },
                Op::InheritCurrent { factor } => GpuOp {
                    head: [OP_INHERIT_CURRENT, channel, encoder.value(factor), 0],
                    f: [0.0; 4],
                },
                Op::Color { color } => {
                    flags |= PROGRAM_HAS_COLOR_OP;
                    GpuOp {
                        head: [OP_COLOR, channel, encoder.color(color), 0],
                        f: [0.0; 4],
                    }
                }
                Op::Size { size } => {
                    flags |= PROGRAM_HAS_SIZE_OP;
                    GpuOp {
                        head: [OP_SIZE, channel, encoder.value(size), 0],
                        f: [0.0; 4],
                    }
                }
                Op::Rotation { rotation } => GpuOp {
                    head: [OP_ROTATION, channel, encoder.value(rotation), 0],
                    f: [0.0; 4],
                },
                Op::TextureSheet { grid, frame, cycles } => {
                    let cells = (grid.x.max(1) as u32)
                        .saturating_mul(grid.y.max(1) as u32)
                        .min(MAX_PACKED);
                    GpuOp {
                        head: [
                            OP_TEXTURE_SHEET | cells << 8,
                            channel,
                            encoder.value(frame),
                            (*cycles).min(MAX_PACKED) << 8,
                        ],
                        f: [0.0; 4],
                    }
                }
            };
        }
        program.counts[2] = ops.len() as u32;

        let trail_width = encoder.value(&effect.trail_width);
        if effect.lifecycle.local && !role.child {
            flags |= PROGRAM_LOCAL;
        }
        if effect.layout.trail {
            flags |= PROGRAM_TRAIL;
        }
        if !role.child {
            if effect.fires.birth {
                flags |= PROGRAM_FIRES_BIRTH;
            }
            if effect.fires.death {
                flags |= PROGRAM_FIRES_DEATH;
            }
            if effect.fires.collision {
                flags |= PROGRAM_FIRES_COLLISION;
            }
        }
        if role.planar {
            flags |= PROGRAM_PLANAR;
        }
        program.flags = [flags, trail_width, 0, 0];

        program.shape = shape(&effect.shape);
        program.shape.head[3] = mesh_triangles;

        if parameters.len() > MAX_PARAMETERS {
            return Err(ProgramOverflow::Parameters);
        }
        for (slot, value) in program.parameters.iter_mut().zip(parameters) {
            *slot = value.to_array();
        }
        if let Some(overflow) = encoder.overflow {
            return Err(overflow);
        }
        program.values[..encoder.values.len()].copy_from_slice(&encoder.values);
        Ok(program)
    }

    /// Encode only the draw-stage fields of `effect` (`trail_width`, the
    /// parameters it reads, and whether the emitter is 2D, which says how
    /// the draws read a particle's rotation) for CPU-simulated emitters drawn
    /// through `draw_gpu.wgsl`. Never fails on effects that exceed GPU sim
    /// limits.
    pub(crate) fn encode_for_draw(effect: &CompiledEffect, parameters: &[Vector4], planar: bool) -> Self {
        let mut program = Self::zeroed();
        let mut encoder = Encoder {
            values: Vec::new(),
            overflow: None,
        };
        let trail_width = encoder.value(&effect.trail_width);
        let flags = if planar { PROGRAM_PLANAR } else { 0 };
        program.flags = [flags, trail_width, 0, 0];
        for (slot, value) in program.parameters.iter_mut().zip(parameters) {
            *slot = value.to_array();
        }
        program.values[..encoder.values.len()].copy_from_slice(&encoder.values);
        if let CompiledValue::Parameter { slot, .. } = effect.trail_width
            && let Some(value) = parameters.get(slot as usize)
            && slot as usize >= MAX_PARAMETERS
        {
            program.values[trail_width as usize].head[2] = 0;
            program.parameters[0] = value.to_array();
        }
        program
    }
}

fn local_flag(local: bool) -> u32 {
    if local { OP_LOCAL } else { 0 }
}

/// The effect's curve rows as `Rgba32Float` texels, `LUT_WIDTH` per row (one
/// zero row for an effect without curves), and the row count.
pub(crate) fn lut_texels(effect: &CompiledEffect) -> (Vec<[f32; 4]>, u32) {
    let rows = effect.luts.rows();
    if rows.is_empty() {
        return (vec![[0.0; 4]; LUT_WIDTH], 1);
    }
    let texels = rows
        .iter()
        .flat_map(|row| row.iter().map(|tap| tap.to_array()))
        .collect();
    (texels, rows.len() as u32)
}

/// A step's emitter transform and velocity, in the step's fields.
pub(crate) fn step_frame(step: &mut GpuStep, position: Vec3, rotation: Quat, velocity: Vec3) {
    step.emitter_position = position.extend(0.0).to_array();
    step.emitter_rotation = rotation.to_array();
    step.emitter_velocity = velocity.extend(0.0).to_array();
}

#[cfg(test)]
#[path = "../tests/gpu/program/mod.rs"]
mod tests;
