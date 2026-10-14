//! Where particles spawn and which way they head.

use acacia_core::AssetId;
#[cfg(feature = "particles3d")]
use acacia_core::AssetRef;
#[cfg(feature = "particles3d")]
use acacia_mesh::Mesh;
use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};

/// A reference to a mesh asset, stored as its id.
///
/// The schema names meshes without depending on the mesh crate, so a 2D-only
/// build reads (and keeps) the same documents a 3D build does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MeshRef(AssetId);

impl MeshRef {
    /// No mesh.
    pub const fn nil() -> Self {
        Self(AssetId::NIL)
    }

    /// The mesh with `id`.
    pub const fn new(id: AssetId) -> Self {
        Self(id)
    }

    /// The mesh's asset id.
    pub const fn id(self) -> AssetId {
        self.0
    }

    /// Whether no mesh is referenced.
    pub fn is_nil(&self) -> bool {
        self.0 == AssetId::NIL
    }
}

impl Default for MeshRef {
    fn default() -> Self {
        Self::nil()
    }
}

#[cfg(feature = "particles3d")]
impl From<AssetRef<Mesh>> for MeshRef {
    fn from(mesh: AssetRef<Mesh>) -> Self {
        Self(mesh.id())
    }
}

#[cfg(feature = "particles3d")]
impl From<MeshRef> for AssetRef<Mesh> {
    fn from(mesh: MeshRef) -> Self {
        AssetRef::new(mesh.0)
    }
}

/// The emitter shape: where in the emitter's frame particles spawn and the
/// direction they start moving in.
///
/// One list covers both dimensions. A shape with no form in the emitter's
/// dimension (a `Circle` on a 3D emitter, a `Sphere` on a 2D one) spawns like
/// `Point`. Directional shapes open along `+Y`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
#[non_exhaustive]
pub enum EmitterShapeDesc {
    /// The emitter origin, heading in a random direction.
    #[default]
    Point,
    /// A sphere, heading outward.
    Sphere {
        /// Sphere radius.
        radius: f32,
    },
    /// The upper (`+Y`) half of a sphere, heading outward.
    Hemisphere {
        /// Sphere radius.
        radius: f32,
    },
    /// A disk at the origin, heading into a cone around `+Y`.
    Cone {
        /// Half-angle of the cone in radians.
        angle: f32,
        /// Radius of the base disk.
        radius: f32,
    },
    /// An axis-aligned box, heading out of a random face.
    Box {
        /// Half the box extents along each axis.
        half_extents: Vec3,
    },
    /// The surface of a mesh (area-weighted), heading along the surface
    /// normal. 3D only; spawns like `Point` until the mesh has loaded.
    MeshSurface {
        /// The mesh whose surface is sampled.
        mesh: MeshRef,
    },
    /// A disk, heading outward. 2D only.
    Circle {
        /// Circle radius.
        radius: f32,
    },
    /// A segment along `X`, heading up (`+Y`). 2D only.
    Edge {
        /// Total length of the segment.
        length: f32,
    },
    /// An axis-aligned rectangle, heading out of a random side. 2D only.
    Rectangle {
        /// Half the rectangle extents along each axis.
        half_extents: Vec2,
    },
}

impl EmitterShapeDesc {
    /// The mesh a `MeshSurface` shape samples.
    pub fn mesh(&self) -> Option<MeshRef> {
        match self {
            Self::MeshSurface { mesh } => Some(*mesh),
            _ => None,
        }
    }

    /// Every number the shape is authored with, for finiteness checks.
    pub(crate) fn authored_numbers(&self) -> Vec<f32> {
        match self {
            Self::Point | Self::MeshSurface { .. } => Vec::new(),
            Self::Sphere { radius } | Self::Hemisphere { radius } | Self::Circle { radius } => {
                vec![*radius]
            }
            Self::Cone { angle, radius } => vec![*angle, *radius],
            Self::Box { half_extents } => half_extents.to_array().to_vec(),
            Self::Edge { length } => vec![*length],
            Self::Rectangle { half_extents } => half_extents.to_array().to_vec(),
        }
    }
}

/// Which part of the shape particles spawn on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[non_exhaustive]
pub enum EmitFrom {
    /// Anywhere inside the shape (the base disk for a cone).
    #[default]
    Volume,
    /// On the shape's surface: a sphere's skin, a box's faces, a disk's rim, a
    /// rectangle's outline.
    Shell,
    /// On the shape's edges: a box's twelve edges; the same as `Shell` for
    /// round shapes and rectangles.
    Edge,
}

fn full_arc() -> f32 {
    std::f32::consts::TAU
}

fn unit_scale() -> Vec3 {
    Vec3::ONE
}

/// Placement and direction adjustments applied on top of the shape.
///
/// The shape is scaled, then rotated (Euler `X`, `Y`, `Z` radians), then
/// offset, all inside the emitter's frame. A 2D emitter uses the `x`/`y`
/// parts of `offset` and `scale` and the `z` part of `rotation`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[non_exhaustive]
pub struct ShapeOptions {
    /// Which part of the shape particles spawn on.
    pub emit_from: EmitFrom,
    /// The slice of a round shape particles spawn in, in radians around its
    /// axis (`+Y` in 3D, `+Z` in 2D), starting at `+X`. `TAU` is the whole
    /// shape.
    #[serde(default = "full_arc")]
    pub arc: f32,
    /// Shape offset from the emitter origin.
    pub offset: Vec3,
    /// Shape rotation as Euler `X`, `Y`, `Z` angles in radians.
    pub rotation: Vec3,
    /// Shape scale per axis.
    #[serde(default = "unit_scale")]
    pub scale: Vec3,
    /// Blend in `[0, 1]` from the shape's direction toward a random one.
    pub randomize_direction: f32,
    /// Blend in `[0, 1]` from the shape's direction toward straight out from
    /// the shape's center.
    pub spherize_direction: f32,
}

impl Default for ShapeOptions {
    fn default() -> Self {
        Self {
            emit_from: EmitFrom::Volume,
            arc: full_arc(),
            offset: Vec3::ZERO,
            rotation: Vec3::ZERO,
            scale: unit_scale(),
            randomize_direction: 0.0,
            spherize_direction: 0.0,
        }
    }
}

impl ShapeOptions {
    /// Whether every option is at its default (the shape is used as authored).
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// Every number the options are authored with, for finiteness checks.
    pub(crate) fn authored_numbers(&self) -> Vec<f32> {
        let mut out = vec![self.arc, self.randomize_direction, self.spherize_direction];
        out.extend(self.offset.to_array());
        out.extend(self.rotation.to_array());
        out.extend(self.scale.to_array());
        out
    }
}
