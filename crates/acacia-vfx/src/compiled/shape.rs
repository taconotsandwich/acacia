use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{AssetId, Vector3};
use glam::{EulerRot, Quat, Vec2, Vec3};

use crate::effect::{EmitFrom, EmitterShapeDesc, ShapeOptions};
use crate::events::ParticleDimension;
use crate::mesh_source::SurfaceSamples;
use crate::random::{ParticleRandom, channel};
use crate::space::SimVec;

// ---------------------------------------------------------------------------
// Compiled emitter shape
// ---------------------------------------------------------------------------

/// The geometric part of an [`EmitterShapeDesc`], with non-finite sizes
/// replaced by zero.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum ShapeForm {
    Point,
    Sphere { radius: f32 },
    Hemisphere { radius: f32 },
    Cone { angle: f32, radius: f32 },
    Box { half_extents: Vec3 },
    MeshSurface,
    Circle { radius: f32 },
    Edge { length: f32 },
    Rectangle { half_extents: Vec2 },
}

/// An emitter shape and its options, ready to sample.
///
/// Every draw is keyed by a fixed salt (below `0x100`) or a shape-option
/// channel, so a particle's spawn point is a pure function of its seed. The
/// 3D salts match `particle_spawn.wgsl`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct CompiledShape {
    pub form: ShapeForm,
    /// The mesh a `MeshSurface` shape samples.
    pub mesh: Option<AssetId>,
    pub emit_from: EmitFrom,
    /// Arc of `Cone` and `Circle`, in `[0, TAU]`.
    pub arc: f32,
    pub offset: Vec3,
    pub rotation: Quat,
    /// Rotation about `Z`, the part of `rotation` a 2D emitter uses.
    pub rotation_2d: f32,
    pub scale: Vec3,
    pub randomize: f32,
    pub spherize: f32,
    /// Whether any placement option differs from its default (offset,
    /// rotation, scale, direction blending). Arc and emit-from are part of
    /// the shape draw itself.
    pub placed: bool,
}

fn finite_or_zero(value: f32) -> f32 {
    if value.is_finite() { value } else { 0.0 }
}

fn finite_vec3(value: Vec3) -> Vec3 {
    if value.is_finite() { value } else { Vec3::ZERO }
}

impl CompiledShape {
    pub(crate) fn compile(desc: &EmitterShapeDesc, options: &ShapeOptions) -> Self {
        let form = match desc {
            EmitterShapeDesc::Sphere { radius } => ShapeForm::Sphere {
                radius: finite_or_zero(*radius).max(0.0),
            },
            EmitterShapeDesc::Hemisphere { radius } => ShapeForm::Hemisphere {
                radius: finite_or_zero(*radius).max(0.0),
            },
            EmitterShapeDesc::Cone { angle, radius } => ShapeForm::Cone {
                angle: finite_or_zero(*angle).clamp(0.0, std::f32::consts::PI),
                radius: finite_or_zero(*radius).max(0.0),
            },
            EmitterShapeDesc::Box { half_extents } => ShapeForm::Box {
                half_extents: finite_vec3(half_extents.to_glam()).abs(),
            },
            EmitterShapeDesc::MeshSurface { .. } => ShapeForm::MeshSurface,
            EmitterShapeDesc::Circle { radius } => ShapeForm::Circle {
                radius: finite_or_zero(*radius).max(0.0),
            },
            EmitterShapeDesc::Edge { length } => ShapeForm::Edge {
                length: finite_or_zero(*length).abs(),
            },
            EmitterShapeDesc::Rectangle { half_extents } => ShapeForm::Rectangle {
                half_extents: if half_extents.is_finite() {
                    half_extents.abs().to_glam()
                } else {
                    Vec2::ZERO
                },
            },
            _ => ShapeForm::Point,
        };
        let euler = finite_vec3(options.rotation.to_glam());
        let scale = if options.scale.is_finite() {
            options.scale
        } else {
            Vector3::ONE
        };
        let offset = finite_vec3(options.offset.to_glam());
        let randomize = finite_or_zero(options.randomize_direction).clamp(0.0, 1.0);
        let spherize = finite_or_zero(options.spherize_direction).clamp(0.0, 1.0);
        let placed = offset != Vec3::ZERO
            || euler != Vec3::ZERO
            || scale.to_glam() != Vec3::ONE
            || randomize > 0.0
            || spherize > 0.0;
        Self {
            form,
            mesh: desc.mesh().filter(|mesh| !mesh.is_nil()).map(|mesh| mesh.id()),
            emit_from: options.emit_from,
            arc: if options.arc.is_finite() {
                options.arc.clamp(0.0, std::f32::consts::TAU)
            } else {
                std::f32::consts::TAU
            },
            offset,
            rotation: Quat::from_euler(EulerRot::YXZ, euler.y, euler.x, euler.z),
            rotation_2d: euler.z,
            scale: scale.to_glam(),
            randomize,
            spherize,
            placed,
        }
    }

    /// Whether the shape options leave the plain shape draw untouched.
    #[cfg(test)]
    pub(crate) fn is_plain(&self) -> bool {
        !self.placed && self.emit_from == EmitFrom::Volume && self.arc >= std::f32::consts::TAU
    }

    /// The farthest a spawn point can be from the emitter origin, or `None`
    /// when it depends on a mesh.
    pub(crate) fn extent(&self) -> Option<f32> {
        let form = match self.form {
            ShapeForm::Point => 0.0,
            ShapeForm::Sphere { radius }
            | ShapeForm::Hemisphere { radius }
            | ShapeForm::Cone { radius, .. }
            | ShapeForm::Circle { radius } => radius,
            ShapeForm::Box { half_extents } => half_extents.length(),
            ShapeForm::Edge { length } => length * 0.5,
            ShapeForm::Rectangle { half_extents } => half_extents.length(),
            ShapeForm::MeshSurface => return None,
        };
        Some(form * self.scale.abs().max_element() + self.offset.length())
    }

    /// Sample a `(position, direction)` pair in `V`'s dimension, in the
    /// emitter's frame, with the shape options applied.
    pub(crate) fn sample<V: SimVec>(&self, random: ParticleRandom, mesh: Option<&dyn SurfaceSamples>) -> (V, V) {
        let (position, direction) = match V::DIMENSION {
            ParticleDimension::D3 => self.sample_3d(random, mesh),
            ParticleDimension::D2 => {
                let (position, direction) = self.sample_2d(random);
                (position.extend(0.0), direction.extend(0.0))
            }
        };
        (V::from_vec3(position.to_script()), V::from_vec3(direction.to_script()))
    }

    /// Sample a `(position, direction)` pair for a 3D emitter. Shapes with
    /// no 3D form spawn like `Point`.
    pub(crate) fn sample_3d(&self, random: ParticleRandom, mesh: Option<&dyn SurfaceSamples>) -> (Vec3, Vec3) {
        let volume = self.emit_from == EmitFrom::Volume;
        let (position, direction) = match self.form {
            ShapeForm::Sphere { radius } | ShapeForm::Hemisphere { radius } => {
                let hemisphere = matches!(self.form, ShapeForm::Hemisphere { .. });
                let base = if hemisphere { 0x61 } else { 0x51 };
                let mut dir = random.unit_sphere(base, base + 1).to_glam();
                if hemisphere && dir.y < 0.0 {
                    dir.y = -dir.y;
                }
                let r = if volume {
                    radius * random.unit(base + 2).cbrt()
                } else {
                    radius
                };
                let position = dir * r;
                let out = position.normalize_or_zero();
                (position, if out == Vec3::ZERO { dir } else { out })
            }
            ShapeForm::Cone { angle, radius } => {
                let theta = random.unit(0x71) * self.arc;
                let disk = if volume {
                    radius * random.unit(0x72).sqrt()
                } else {
                    radius
                };
                let position = Vec3::new(disk * theta.cos(), 0.0, disk * theta.sin());
                let cos_angle = angle.cos();
                let cos_phi = cos_angle + (1.0 - cos_angle) * random.unit(0x73);
                let sin_phi = (1.0 - cos_phi * cos_phi).max(0.0).sqrt();
                let azimuth = random.unit(0x74) * self.arc;
                let dir = Vec3::new(sin_phi * azimuth.cos(), cos_phi, sin_phi * azimuth.sin());
                (position, dir.normalize_or_zero())
            }
            ShapeForm::Box { half_extents } => sample_box(half_extents, self.emit_from, random),
            ShapeForm::MeshSurface => match mesh {
                Some(mesh) => sample_mesh(mesh, random),
                None => (Vec3::ZERO, random.unit_sphere(0x41, 0x42).to_glam()),
            },
            _ => (Vec3::ZERO, random.unit_sphere(0x41, 0x42).to_glam()),
        };
        if !self.placed {
            return (position, direction);
        }
        let position = self.rotation * (position * self.scale) + self.offset;
        let mut direction = (self.rotation * direction).normalize_or(direction);
        if self.spherize > 0.0 {
            let out = position.normalize_or_zero();
            if out != Vec3::ZERO {
                direction = direction.lerp(out, self.spherize).normalize_or(out);
            }
        }
        if self.randomize > 0.0 {
            let other = random.unit_sphere(channel::RANDOMIZE_DIRECTION, channel::RANDOMIZE_DIRECTION + 1);
            direction = direction
                .lerp(other.to_glam(), self.randomize)
                .normalize_or(other.to_glam());
        }
        (position, direction)
    }

    /// Sample a `(position, direction)` pair for a 2D emitter. Shapes with
    /// no 2D form spawn like `Point`.
    pub(crate) fn sample_2d(&self, random: ParticleRandom) -> (Vec2, Vec2) {
        let volume = self.emit_from == EmitFrom::Volume;
        let (position, direction) = match self.form {
            ShapeForm::Circle { radius } => {
                let angle = random.unit(0xA1) * self.arc;
                let r = if volume {
                    radius * random.unit(0xA2).sqrt()
                } else {
                    radius
                };
                let rim = Vec2::new(angle.cos(), angle.sin());
                let position = rim * r;
                (position, position.normalize_or(rim))
            }
            ShapeForm::Edge { length } => {
                let half = length * 0.5;
                (Vec2::new(random.range(0xB1, -half, half), 0.0), Vec2::Y)
            }
            ShapeForm::Rectangle { half_extents } => sample_rectangle(half_extents, volume, random),
            _ => (Vec2::ZERO, random.unit_circle(0x41).to_glam()),
        };
        if !self.placed {
            return (position, direction);
        }
        let turn = Vec2::from_angle(self.rotation_2d);
        let position = turn.rotate(position * self.scale.truncate()) + self.offset.truncate();
        let mut direction = turn.rotate(direction).normalize_or(direction);
        if self.spherize > 0.0 {
            let out = position.normalize_or_zero();
            if out != Vec2::ZERO {
                direction = direction.lerp(out, self.spherize).normalize_or(out);
            }
        }
        if self.randomize > 0.0 {
            let other = random.unit_circle(channel::RANDOMIZE_DIRECTION);
            direction = direction
                .lerp(other.to_glam(), self.randomize)
                .normalize_or(other.to_glam());
        }
        (position, direction)
    }
}

/// The six box face normals in the order the GPU kernel picks them.
const BOX_FACES: [Vec3; 6] = [Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y, Vec3::Z, Vec3::NEG_Z];

fn sample_box(half: Vec3, from: EmitFrom, random: ParticleRandom) -> (Vec3, Vec3) {
    let mut position = Vec3::new(
        random.range(0x81, -half.x, half.x),
        random.range(0x82, -half.y, half.y),
        random.range(0x83, -half.z, half.z),
    );
    let face = BOX_FACES[(random.bits(0x84) % 6) as usize];
    match from {
        EmitFrom::Volume => (position, face),
        EmitFrom::Shell => {
            // A face, picked in proportion to its area, then pinned to it.
            let areas = [half.y * half.z, half.x * half.z, half.x * half.y];
            let axis = pick_weighted(&areas, random.unit(channel::EMIT_FROM));
            let positive = random.bits(channel::EMIT_FROM + 1) & 1 == 0;
            let sign = if positive { 1.0 } else { -1.0 };
            position[axis] = half[axis] * sign;
            (position, BOX_FACES[axis * 2 + usize::from(!positive)])
        }
        _ => {
            // An edge, picked in proportion to its length; it runs along
            // `axis` with the other two coordinates pinned to corners.
            let lengths = [half.x, half.y, half.z];
            let axis = pick_weighted(&lengths, random.unit(channel::EMIT_FROM));
            let corner = random.bits(channel::EMIT_FROM + 1);
            let mut normal = Vec3::ZERO;
            for (bit, other) in (0..3).filter(|other| *other != axis).enumerate() {
                let sign = if corner >> bit & 1 == 0 { 1.0 } else { -1.0 };
                position[other] = half[other] * sign;
                normal[other] = sign;
            }
            (position, normal.normalize_or(face))
        }
    }
}

fn sample_rectangle(half: Vec2, volume: bool, random: ParticleRandom) -> (Vec2, Vec2) {
    const EDGES: [Vec2; 4] = [Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y];
    let mut position = Vec2::new(random.range(0xC1, -half.x, half.x), random.range(0xC2, -half.y, half.y));
    if volume {
        return (position, EDGES[(random.bits(0xC3) % 4) as usize]);
    }
    // A side, picked in proportion to its length: the vertical sides (pinned
    // in x) are `2 * half.y` long, the horizontal ones `2 * half.x`.
    let axis = pick_weighted(&[half.y, half.x], random.unit(channel::EMIT_FROM));
    let positive = random.bits(channel::EMIT_FROM + 1) & 1 == 0;
    let sign = if positive { 1.0 } else { -1.0 };
    position[axis] = half[axis] * sign;
    (position, EDGES[axis * 2 + usize::from(!positive)])
}

/// The index whose weight bucket `u` (in `[0, 1)`) lands in; `0` when every
/// weight is zero.
fn pick_weighted(weights: &[f32], u: f32) -> usize {
    let total: f32 = weights.iter().sum();
    if total <= 0.0 || !total.is_finite() {
        return 0;
    }
    let mut target = u * total;
    for (index, weight) in weights.iter().enumerate() {
        if target < *weight {
            return index;
        }
        target -= weight;
    }
    weights.len() - 1
}

fn sample_mesh(mesh: &dyn SurfaceSamples, random: ParticleRandom) -> (Vec3, Vec3) {
    mesh.sample([random.unit(0x91), random.unit(0x92), random.unit(0x93)])
        .to_glam()
}
