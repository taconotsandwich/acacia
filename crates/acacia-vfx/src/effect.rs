//! The `ParticleEffect` asset and its serializable, dimension-agnostic
//! descriptors.
//!
//! The runtime particle types ([`EmitterShape3D`]/[`EmitterShape2D`],
//! [`Modifier`]) are *not* serializable as-is: the shapes are split into two
//! concrete enums whose math differs per dimension, and [`Modifier`] is
//! generic over the particle vector type (`Vec3` vs `Vec2`). On-disk, an effect
//! must describe both dimensions from one document, so this module provides
//! dimension-agnostic *descriptor* mirrors that serde can handle:
//!
//! - [`EmitterShapeDesc`] is the superset of every 3D and 2D shape variant.
//!   [`to_shape_3d`](EmitterShapeDesc::to_shape_3d) /
//!   [`to_shape_2d`](EmitterShapeDesc::to_shape_2d) project it onto a concrete
//!   runtime shape, falling back to `Point` for variants that don't apply to
//!   the requested dimension (e.g. a `Circle` has no 3D form).
//! - [`ModifierDesc`] mirrors every [`Modifier`] variant, storing vector-valued
//!   fields as [`Vec3`] (and vector curves as `Curve<Vec3>`).
//!   [`to_modifier`](ModifierDesc::to_modifier) reconstructs a runtime
//!   `Modifier<V>` for *either* dimension by projecting each `Vec3` through
//!   [`ParticleVec::from_vec3`].
//!
//! ## Asset references
//!
//! [`Handle<T>`](acacia_loader::Handle) is a runtime-only, ref-counted pointer
//! and is deliberately not `serde`-friendly (mirroring `acacia-render2d` /
//! `acacia-render`). On-disk asset references are therefore stored as the
//! engine's serializable [`AssetRef<T>`] (a typed `AssetId` wrapper) or a plain
//! [`AssetId`]:
//!
//! - The optional `texture` is stored as a bare [`AssetId`]. The concrete
//!   `Texture` type lives in `acacia-gpu`, which this crate intentionally does
//!   not depend on (keeping the data layer light); a later unit resolves the id
//!   into a real texture handle.
//! - A `MeshSurface` shape stores its mesh as [`AssetRef<Mesh>`] — `Mesh` is an
//!   [`Asset`] reachable through the existing `acacia-mesh` dependency, so the
//!   id can be kept type-safe here.

use acacia_core::{Asset, AssetId, AssetRef, Resource};
use acacia_loader::Handle;
use acacia_mesh::Mesh;
use glam::{UVec2, Vec2, Vec3, Vec4};
use serde::{Deserialize, Serialize};

use crate::budget::CullingConfig;
use crate::buffer::ParticleVec;
use crate::curve::{Curve, Gradient, Lerp};
use crate::events::EventConfig;
use crate::lod::LodConfig;
use crate::modifier::{InheritMode, Modifier, SubEmitterEvent};
use crate::shape::{EmitterShape2D, EmitterShape3D};

// ---------------------------------------------------------------------------
// EmitterShapeDesc
// ---------------------------------------------------------------------------

/// Serializable, dimension-agnostic description of an emitter shape.
///
/// This is the on-disk superset of [`EmitterShape3D`] and [`EmitterShape2D`].
/// Use [`to_shape_3d`](Self::to_shape_3d) / [`to_shape_2d`](Self::to_shape_2d)
/// to project onto the concrete runtime enum for a given dimension. Variants
/// that have no meaning in the requested dimension fall back to `Point`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum EmitterShapeDesc {
    /// A single point at the origin. Valid in both dimensions.
    #[default]
    Point,
    /// 3D solid sphere of the given radius. Falls back to `Point` in 2D.
    Sphere {
        /// Sphere radius.
        radius: f32,
    },
    /// 3D upper (`+Y`) hemisphere. Falls back to `Point` in 2D.
    Hemisphere {
        /// Sphere radius.
        radius: f32,
    },
    /// 3D cone opening along `+Y`. Falls back to `Point` in 2D.
    Cone {
        /// Half-angle of the cone in radians.
        angle: f32,
        /// Radius of the cone base disk.
        radius: f32,
        /// Length of the cone along its axis.
        length: f32,
    },
    /// 3D axis-aligned box centered at the origin. Falls back to `Point` in 2D.
    Box {
        /// Half the box extents along each axis.
        half_extents: Vec3,
    },
    /// 3D mesh-surface spawn (area-weighted). Falls back to `Point` in 2D.
    MeshSurface {
        /// Reference to the mesh whose surface is sampled.
        mesh: AssetRef<Mesh>,
    },
    /// 2D filled circle. Falls back to `Point` in 3D.
    Circle {
        /// Circle radius.
        radius: f32,
    },
    /// 2D horizontal edge centered at the origin. Falls back to `Point` in 3D.
    Edge {
        /// Total length of the edge.
        length: f32,
    },
    /// 2D axis-aligned rectangle. Falls back to `Point` in 3D.
    Rectangle {
        /// Half the rectangle extents along each axis.
        half_extents: Vec2,
    },
}

impl EmitterShapeDesc {
    /// Project to a concrete [`EmitterShape3D`].
    ///
    /// The 2D-only variants (`Circle`, `Edge`, `Rectangle`) have no 3D form and
    /// fall back to [`EmitterShape3D::Point`].
    ///
    /// `MeshSurface` resolves its [`AssetRef<Mesh>`] into a fresh
    /// [`Handle<Mesh>`] in the `NotLoaded` state; the asset system is expected
    /// to drive it to `Loaded` before sampling.
    pub fn to_shape_3d(&self) -> EmitterShape3D {
        match self {
            EmitterShapeDesc::Point => EmitterShape3D::Point,
            EmitterShapeDesc::Sphere { radius } => EmitterShape3D::Sphere { radius: *radius },
            EmitterShapeDesc::Hemisphere { radius } => {
                EmitterShape3D::Hemisphere { radius: *radius }
            }
            EmitterShapeDesc::Cone {
                angle,
                radius,
                length,
            } => EmitterShape3D::Cone {
                angle: *angle,
                radius: *radius,
                length: *length,
            },
            EmitterShapeDesc::Box { half_extents } => EmitterShape3D::Box {
                half_extents: *half_extents,
            },
            EmitterShapeDesc::MeshSurface { mesh } => EmitterShape3D::MeshSurface {
                mesh: Handle::new(mesh.id()),
            },
            // 2D-only variants have no 3D analogue.
            EmitterShapeDesc::Circle { .. }
            | EmitterShapeDesc::Edge { .. }
            | EmitterShapeDesc::Rectangle { .. } => EmitterShape3D::Point,
        }
    }

    /// Project to a concrete [`EmitterShape2D`].
    ///
    /// The 3D-only variants (`Sphere`, `Hemisphere`, `Cone`, `Box`,
    /// `MeshSurface`) have no 2D form and fall back to
    /// [`EmitterShape2D::Point`].
    pub fn to_shape_2d(&self) -> EmitterShape2D {
        match self {
            EmitterShapeDesc::Point => EmitterShape2D::Point,
            EmitterShapeDesc::Circle { radius } => EmitterShape2D::Circle { radius: *radius },
            EmitterShapeDesc::Edge { length } => EmitterShape2D::Edge { length: *length },
            EmitterShapeDesc::Rectangle { half_extents } => EmitterShape2D::Rectangle {
                half_extents: *half_extents,
            },
            // 3D-only variants have no 2D analogue.
            EmitterShapeDesc::Sphere { .. }
            | EmitterShapeDesc::Hemisphere { .. }
            | EmitterShapeDesc::Cone { .. }
            | EmitterShapeDesc::Box { .. }
            | EmitterShapeDesc::MeshSurface { .. } => EmitterShape2D::Point,
        }
    }
}

// ---------------------------------------------------------------------------
// ModifierDesc
// ---------------------------------------------------------------------------

/// Serializable mirror of [`Modifier`], dimension-agnostic.
///
/// Vector-valued fields are stored as [`Vec3`] and vector curves as
/// `Curve<Vec3>`; [`to_modifier`](Self::to_modifier) projects them onto the
/// runtime particle vector type via [`ParticleVec::from_vec3`] (identity for
/// 3D, `xy` truncation for 2D). All other fields map across unchanged.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ModifierDesc {
    /// See [`Modifier::Gravity`].
    Gravity {
        /// Acceleration applied every second (`Vec3`; projected per dimension).
        acceleration: Vec3,
    },
    /// See [`Modifier::ForceOverLifetime`].
    ForceOverLifetime {
        /// Acceleration curve keyed on normalized lifetime.
        curve: Curve<Vec3>,
    },
    /// See [`Modifier::VelocityOverLifetime`].
    VelocityOverLifetime {
        /// Velocity-offset curve keyed on normalized lifetime.
        curve: Curve<Vec3>,
    },
    /// See [`Modifier::Noise`].
    Noise {
        /// Spatial frequency of the flow field.
        frequency: f32,
        /// Peak velocity contribution per second.
        amplitude: f32,
        /// Number of fractal octaves (clamped `>= 1` at apply time).
        octaves: u32,
        /// Rate at which the field scrolls over time.
        scroll_speed: f32,
    },
    /// See [`Modifier::LinearDrag`].
    LinearDrag {
        /// Drag coefficient (per second).
        drag: f32,
    },
    /// See [`Modifier::LimitVelocity`].
    LimitVelocity {
        /// Maximum allowed speed.
        max_speed: f32,
        /// Blend factor in `[0, 1]` toward the clamped speed.
        damping: f32,
    },
    /// See [`Modifier::InheritVelocity`].
    InheritVelocity {
        /// Fraction of the emitter velocity to inherit.
        factor: f32,
        /// Whether inheritance happens at spawn or per-frame.
        mode: InheritModeDesc,
    },
    /// See [`Modifier::ColorOverLifetime`].
    ColorOverLifetime {
        /// RGBA gradient keyed on normalized lifetime.
        gradient: Gradient<Vec4>,
    },
    /// See [`Modifier::SizeOverLifetime`].
    SizeOverLifetime {
        /// Size curve keyed on normalized lifetime.
        curve: Curve<f32>,
    },
    /// See [`Modifier::RotationOverLifetime`].
    RotationOverLifetime {
        /// Rotation curve (radians) keyed on normalized lifetime.
        curve: Curve<f32>,
    },
    /// See [`Modifier::TextureSheetAnimation`].
    TextureSheetAnimation {
        /// Sprite sheet grid dimensions (`columns`, `rows`).
        grid: UVec2,
        /// Curve in `[0, 1]` describing playback progress over lifetime.
        frame_curve: Curve<f32>,
        /// How many times to loop the sheet across one lifetime.
        cycles: u32,
    },
    /// See [`Modifier::SubEmitterTrigger`].
    SubEmitterTrigger {
        /// Which particle event fires the child emitter.
        event: SubEmitterEventDesc,
    },
}

/// Serializable mirror of [`InheritMode`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum InheritModeDesc {
    /// Apply inherited velocity once, at spawn. See [`InheritMode::Initial`].
    Initial,
    /// Add a fraction of the emitter velocity each frame. See
    /// [`InheritMode::Current`].
    Current,
}

impl From<InheritModeDesc> for InheritMode {
    fn from(value: InheritModeDesc) -> Self {
        match value {
            InheritModeDesc::Initial => InheritMode::Initial,
            InheritModeDesc::Current => InheritMode::Current,
        }
    }
}

/// Serializable mirror of [`SubEmitterEvent`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SubEmitterEventDesc {
    /// Fired when a particle is born. See [`SubEmitterEvent::Birth`].
    Birth,
    /// Fired when a particle dies. See [`SubEmitterEvent::Death`].
    Death,
    /// Fired on world collision. See [`SubEmitterEvent::Collision`].
    Collision,
}

impl From<SubEmitterEventDesc> for SubEmitterEvent {
    fn from(value: SubEmitterEventDesc) -> Self {
        match value {
            SubEmitterEventDesc::Birth => SubEmitterEvent::Birth,
            SubEmitterEventDesc::Death => SubEmitterEvent::Death,
            SubEmitterEventDesc::Collision => SubEmitterEvent::Collision,
        }
    }
}

/// Project a `Curve<Vec3>` onto a `Curve<V>` by mapping each key value through
/// [`ParticleVec::from_vec3`]. Key times are preserved.
fn curve_vec3_to<V: ParticleVec + Lerp>(curve: &Curve<Vec3>) -> Curve<V> {
    Curve::from_keys(
        curve
            .keys()
            .iter()
            .map(|key| crate::curve::CurveKey::new(key.t, V::from_vec3(key.value)))
            .collect(),
    )
}

impl ModifierDesc {
    /// Reconstruct the runtime [`Modifier<V>`] for the requested dimension.
    ///
    /// Vector-valued fields (`Vec3` / `Curve<Vec3>`) are projected through
    /// [`ParticleVec::from_vec3`]: identity for [`Vec3`], `xy` truncation for
    /// [`Vec2`]. For example, a `Gravity { acceleration: (0, -9.81, 0) }`
    /// descriptor yields a 2D gravity of `(0, -9.81)`.
    pub fn to_modifier<V: ParticleVec + Lerp>(&self) -> Modifier<V> {
        match self {
            ModifierDesc::Gravity { acceleration } => Modifier::Gravity {
                acceleration: V::from_vec3(*acceleration),
            },
            ModifierDesc::ForceOverLifetime { curve } => Modifier::ForceOverLifetime {
                curve: curve_vec3_to::<V>(curve),
            },
            ModifierDesc::VelocityOverLifetime { curve } => Modifier::VelocityOverLifetime {
                curve: curve_vec3_to::<V>(curve),
            },
            ModifierDesc::Noise {
                frequency,
                amplitude,
                octaves,
                scroll_speed,
            } => Modifier::Noise {
                frequency: *frequency,
                amplitude: *amplitude,
                octaves: *octaves,
                scroll_speed: *scroll_speed,
            },
            ModifierDesc::LinearDrag { drag } => Modifier::LinearDrag { drag: *drag },
            ModifierDesc::LimitVelocity { max_speed, damping } => Modifier::LimitVelocity {
                max_speed: *max_speed,
                damping: *damping,
            },
            ModifierDesc::InheritVelocity { factor, mode } => Modifier::InheritVelocity {
                factor: *factor,
                mode: (*mode).into(),
            },
            ModifierDesc::ColorOverLifetime { gradient } => Modifier::ColorOverLifetime {
                gradient: gradient.clone(),
            },
            ModifierDesc::SizeOverLifetime { curve } => Modifier::SizeOverLifetime {
                curve: curve.clone(),
            },
            ModifierDesc::RotationOverLifetime { curve } => Modifier::RotationOverLifetime {
                curve: curve.clone(),
            },
            ModifierDesc::TextureSheetAnimation {
                grid,
                frame_curve,
                cycles,
            } => Modifier::TextureSheetAnimation {
                grid: *grid,
                frame_curve: frame_curve.clone(),
                cycles: *cycles,
            },
            ModifierDesc::SubEmitterTrigger { event } => Modifier::SubEmitterTrigger {
                event: (*event).into(),
            },
        }
    }
}

// ---------------------------------------------------------------------------
// Burst / RenderMode / SortMode
// ---------------------------------------------------------------------------

/// A scheduled burst of particles emitted on top of the continuous spawn rate.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Burst {
    /// Emitter time (seconds) at which the burst first fires.
    pub time: f32,
    /// Number of particles released per cycle.
    pub count: u32,
    /// How many times the burst repeats. `0` means a single one-shot fire.
    pub cycles: u32,
    /// Seconds between repeated cycles.
    pub interval: f32,
}

impl Default for Burst {
    fn default() -> Self {
        Self {
            time: 0.0,
            count: 0,
            cycles: 0,
            interval: 0.0,
        }
    }
}

/// How particles are turned into renderable geometry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum RenderMode {
    /// Camera-facing quad (the default).
    #[default]
    Billboard,
    /// Quad stretched along the velocity direction.
    StretchedBillboard,
    /// An instanced mesh per particle.
    Mesh,
    /// A connected ribbon following each particle.
    Trail,
}

/// How particles are sorted before drawing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SortMode {
    /// No sorting (cheapest; correct for additive blending).
    #[default]
    None,
    /// Sort whole emitters against each other by distance.
    PerEmitter,
    /// Sort individual particles back-to-front.
    PerParticle,
}

// ---------------------------------------------------------------------------
// ParticleEffect (asset)
// ---------------------------------------------------------------------------

/// The backend-agnostic particle effect asset (`.acaciavfx`).
///
/// Describes emitter behavior without committing to a CPU or GPU backend; the
/// backend is chosen per-emitter on the [`crate::emitter::ParticleEmitter`]
/// component. Built from a TOML document by a loader unit (not implemented
/// here); this type only defines the data model and the descriptor → runtime
/// accessors.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParticleEffect {
    /// Continuous spawn rate in particles per second.
    pub spawn_rate: f32,
    /// Inclusive `(min, max)` initial speed range.
    pub speed_range: (f32, f32),
    /// Inclusive `(min, max)` particle lifetime range in seconds.
    pub lifetime_range: (f32, f32),
    /// Hard cap on simultaneously live particles.
    pub max_particles: u32,
    /// Where (and in which direction) particles spawn.
    #[serde(default)]
    pub shape: EmitterShapeDesc,
    /// Ordered modifiers applied to the buffer each frame.
    #[serde(default)]
    pub modifiers: Vec<ModifierDesc>,
    /// How particles are rendered.
    #[serde(default)]
    pub render_mode: RenderMode,
    /// How particles are sorted before drawing.
    #[serde(default)]
    pub sorting: SortMode,
    /// Scheduled bursts on top of the continuous spawn rate.
    #[serde(default)]
    pub bursts: Vec<Burst>,
    /// Soft-particle fade distance in world units, if enabled.
    #[serde(default)]
    pub soft_distance: Option<f32>,
    /// Optional particle texture, referenced by asset id.
    ///
    /// Stored as a bare [`AssetId`] rather than a typed handle: the `Texture`
    /// type lives in `acacia-gpu`, which this crate does not depend on. A later
    /// unit resolves this id into a real texture handle.
    #[serde(default)]
    pub texture: Option<AssetId>,
    /// Optional distance LOD configuration. `None` (default) disables LOD: the
    /// emitter always spawns at the full rate. See [`LodConfig`] and
    /// [`crate::lod::lod_spawn_scale`].
    #[serde(default)]
    pub lod: Option<LodConfig>,
    /// Per-emitter particle event opt-in (death / collision). Defaults to
    /// all-off (zero overhead). See [`EventConfig`].
    #[serde(default)]
    pub events: EventConfig,
    /// Frustum-culling behavior (off-screen simulation toggle). Defaults to
    /// simulating while culled. See [`CullingConfig`].
    #[serde(default)]
    pub culling: CullingConfig,
}

impl Default for ParticleEffect {
    fn default() -> Self {
        Self {
            spawn_rate: 10.0,
            speed_range: (1.0, 1.0),
            lifetime_range: (1.0, 1.0),
            max_particles: 1000,
            shape: EmitterShapeDesc::Point,
            modifiers: Vec::new(),
            render_mode: RenderMode::Billboard,
            sorting: SortMode::None,
            bursts: Vec::new(),
            soft_distance: None,
            texture: None,
            lod: None,
            events: EventConfig::default(),
            culling: CullingConfig::default(),
        }
    }
}

impl ParticleEffect {
    /// Build the runtime 3D modifier list from the stored descriptors.
    pub fn modifiers_3d(&self) -> Vec<Modifier<Vec3>> {
        self.modifiers
            .iter()
            .map(ModifierDesc::to_modifier)
            .collect()
    }

    /// Build the runtime 2D modifier list from the stored descriptors.
    pub fn modifiers_2d(&self) -> Vec<Modifier<Vec2>> {
        self.modifiers
            .iter()
            .map(ModifierDesc::to_modifier)
            .collect()
    }
}

impl Resource for ParticleEffect {}
impl Asset for ParticleEffect {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curve::CurveKey;

    #[test]
    fn shape_desc_to_shape_3d_maps_3d_variants() {
        assert_eq!(EmitterShapeDesc::Point.to_shape_3d(), EmitterShape3D::Point);
        assert_eq!(
            EmitterShapeDesc::Sphere { radius: 2.0 }.to_shape_3d(),
            EmitterShape3D::Sphere { radius: 2.0 }
        );
        assert_eq!(
            EmitterShapeDesc::Hemisphere { radius: 1.5 }.to_shape_3d(),
            EmitterShape3D::Hemisphere { radius: 1.5 }
        );
        assert_eq!(
            EmitterShapeDesc::Cone {
                angle: 0.5,
                radius: 0.3,
                length: 2.0,
            }
            .to_shape_3d(),
            EmitterShape3D::Cone {
                angle: 0.5,
                radius: 0.3,
                length: 2.0,
            }
        );
        assert_eq!(
            EmitterShapeDesc::Box {
                half_extents: Vec3::new(1.0, 2.0, 3.0),
            }
            .to_shape_3d(),
            EmitterShape3D::Box {
                half_extents: Vec3::new(1.0, 2.0, 3.0),
            }
        );
    }

    #[test]
    fn shape_desc_mesh_surface_preserves_asset_id() {
        let id = AssetId::new();
        let shape = EmitterShapeDesc::MeshSurface {
            mesh: AssetRef::new(id),
        }
        .to_shape_3d();
        match shape {
            EmitterShape3D::MeshSurface { mesh } => assert_eq!(mesh.id(), id),
            other => panic!("expected MeshSurface, got {other:?}"),
        }
    }

    #[test]
    fn shape_desc_2d_only_variants_fall_back_to_point_in_3d() {
        assert_eq!(
            EmitterShapeDesc::Circle { radius: 1.0 }.to_shape_3d(),
            EmitterShape3D::Point
        );
        assert_eq!(
            EmitterShapeDesc::Edge { length: 1.0 }.to_shape_3d(),
            EmitterShape3D::Point
        );
        assert_eq!(
            EmitterShapeDesc::Rectangle {
                half_extents: Vec2::ONE,
            }
            .to_shape_3d(),
            EmitterShape3D::Point
        );
    }

    #[test]
    fn shape_desc_to_shape_2d_maps_2d_variants() {
        assert_eq!(EmitterShapeDesc::Point.to_shape_2d(), EmitterShape2D::Point);
        assert_eq!(
            EmitterShapeDesc::Circle { radius: 2.0 }.to_shape_2d(),
            EmitterShape2D::Circle { radius: 2.0 }
        );
        assert_eq!(
            EmitterShapeDesc::Edge { length: 3.0 }.to_shape_2d(),
            EmitterShape2D::Edge { length: 3.0 }
        );
        assert_eq!(
            EmitterShapeDesc::Rectangle {
                half_extents: Vec2::new(1.0, 2.0),
            }
            .to_shape_2d(),
            EmitterShape2D::Rectangle {
                half_extents: Vec2::new(1.0, 2.0),
            }
        );
    }

    #[test]
    fn shape_desc_3d_only_variants_fall_back_to_point_in_2d() {
        assert_eq!(
            EmitterShapeDesc::Sphere { radius: 1.0 }.to_shape_2d(),
            EmitterShape2D::Point
        );
        assert_eq!(
            EmitterShapeDesc::Hemisphere { radius: 1.0 }.to_shape_2d(),
            EmitterShape2D::Point
        );
        assert_eq!(
            EmitterShapeDesc::Cone {
                angle: 0.5,
                radius: 1.0,
                length: 1.0,
            }
            .to_shape_2d(),
            EmitterShape2D::Point
        );
        assert_eq!(
            EmitterShapeDesc::Box {
                half_extents: Vec3::ONE,
            }
            .to_shape_2d(),
            EmitterShape2D::Point
        );
        assert_eq!(
            EmitterShapeDesc::MeshSurface {
                mesh: AssetRef::new(AssetId::new()),
            }
            .to_shape_2d(),
            EmitterShape2D::Point
        );
    }

    #[test]
    fn modifier_desc_gravity_projects_to_3d_and_2d() {
        let desc = ModifierDesc::Gravity {
            acceleration: Vec3::new(0.0, -9.81, 1.0),
        };
        assert_eq!(
            desc.to_modifier::<Vec3>(),
            Modifier::Gravity {
                acceleration: Vec3::new(0.0, -9.81, 1.0),
            }
        );
        // 2D drops the z component.
        assert_eq!(
            desc.to_modifier::<Vec2>(),
            Modifier::Gravity {
                acceleration: Vec2::new(0.0, -9.81),
            }
        );
    }

    #[test]
    fn modifier_desc_force_curve_projects_keys() {
        let desc = ModifierDesc::ForceOverLifetime {
            curve: Curve::from_keys(vec![
                CurveKey::new(0.0, Vec3::new(1.0, 2.0, 3.0)),
                CurveKey::new(1.0, Vec3::new(4.0, 5.0, 6.0)),
            ]),
        };
        let m3 = desc.to_modifier::<Vec3>();
        match m3 {
            Modifier::ForceOverLifetime { curve } => {
                assert_eq!(curve.keys()[0].value, Vec3::new(1.0, 2.0, 3.0));
                assert_eq!(curve.keys()[1].value, Vec3::new(4.0, 5.0, 6.0));
            }
            other => panic!("expected ForceOverLifetime, got {other:?}"),
        }
        let m2 = desc.to_modifier::<Vec2>();
        match m2 {
            Modifier::ForceOverLifetime { curve } => {
                assert_eq!(curve.keys()[0].value, Vec2::new(1.0, 2.0));
                assert_eq!(curve.keys()[1].value, Vec2::new(4.0, 5.0));
            }
            other => panic!("expected ForceOverLifetime, got {other:?}"),
        }
    }

    #[test]
    fn modifier_desc_scalar_and_enum_variants_map() {
        assert_eq!(
            ModifierDesc::LinearDrag { drag: 0.5 }.to_modifier::<Vec3>(),
            Modifier::LinearDrag { drag: 0.5 }
        );
        assert_eq!(
            ModifierDesc::InheritVelocity {
                factor: 0.25,
                mode: InheritModeDesc::Current,
            }
            .to_modifier::<Vec2>(),
            Modifier::InheritVelocity {
                factor: 0.25,
                mode: InheritMode::Current,
            }
        );
        assert_eq!(
            ModifierDesc::SubEmitterTrigger {
                event: SubEmitterEventDesc::Death,
            }
            .to_modifier::<Vec3>(),
            Modifier::SubEmitterTrigger {
                event: SubEmitterEvent::Death,
            }
        );
    }

    #[test]
    fn modifier_desc_color_over_lifetime_preserves_gradient() {
        let desc = ModifierDesc::ColorOverLifetime {
            gradient: Gradient::from_keys(vec![
                CurveKey::new(0.0, Vec4::new(1.0, 0.0, 0.0, 1.0)),
                CurveKey::new(1.0, Vec4::new(0.0, 0.0, 1.0, 0.0)),
            ]),
        };
        match desc.to_modifier::<Vec3>() {
            Modifier::ColorOverLifetime { gradient } => {
                assert_eq!(gradient.keys().len(), 2);
                assert_eq!(gradient.keys()[0].value, Vec4::new(1.0, 0.0, 0.0, 1.0));
            }
            other => panic!("expected ColorOverLifetime, got {other:?}"),
        }
    }

    #[test]
    fn effect_modifiers_3d_and_2d_accessors() {
        let effect = ParticleEffect {
            modifiers: vec![
                ModifierDesc::Gravity {
                    acceleration: Vec3::new(0.0, -9.81, 0.0),
                },
                ModifierDesc::LinearDrag { drag: 0.1 },
            ],
            ..Default::default()
        };
        let m3 = effect.modifiers_3d();
        let m2 = effect.modifiers_2d();
        assert_eq!(m3.len(), 2);
        assert_eq!(m2.len(), 2);
        assert_eq!(
            m3[0],
            Modifier::Gravity {
                acceleration: Vec3::new(0.0, -9.81, 0.0),
            }
        );
        assert_eq!(
            m2[0],
            Modifier::Gravity {
                acceleration: Vec2::new(0.0, -9.81),
            }
        );
    }

    #[test]
    fn particle_effect_default_is_sane() {
        let effect = ParticleEffect::default();
        assert_eq!(effect.shape, EmitterShapeDesc::Point);
        assert_eq!(effect.render_mode, RenderMode::Billboard);
        assert_eq!(effect.sorting, SortMode::None);
        assert!(effect.modifiers.is_empty());
        assert!(effect.bursts.is_empty());
        assert!(effect.texture.is_none());
    }

    fn sample_effect() -> ParticleEffect {
        ParticleEffect {
            spawn_rate: 100.0,
            speed_range: (2.0, 5.0),
            lifetime_range: (1.0, 3.0),
            max_particles: 1000,
            shape: EmitterShapeDesc::Cone {
                angle: std::f32::consts::FRAC_PI_6,
                radius: 0.5,
                length: 2.0,
            },
            modifiers: vec![
                ModifierDesc::Gravity {
                    acceleration: Vec3::new(0.0, -9.81, 0.0),
                },
                ModifierDesc::LinearDrag { drag: 0.5 },
                ModifierDesc::SizeOverLifetime {
                    curve: Curve::from_keys(vec![
                        CurveKey::new(0.0, 0.1),
                        CurveKey::new(0.3, 0.5),
                        CurveKey::new(1.0, 0.2),
                    ]),
                },
            ],
            render_mode: RenderMode::Billboard,
            sorting: SortMode::PerEmitter,
            bursts: vec![Burst {
                time: 0.0,
                count: 50,
                cycles: 0,
                interval: 0.0,
            }],
            soft_distance: Some(0.5),
            texture: Some(AssetId::new()),
            lod: Some(LodConfig {
                near: 20.0,
                far: 50.0,
                factor: 0.5,
            }),
            events: EventConfig {
                death: true,
                collision: true,
                collision_layers: 0xFF,
            },
            culling: CullingConfig {
                simulate_off_screen: false,
            },
        }
    }

    #[test]
    fn particle_effect_toml_round_trip() {
        let effect = sample_effect();
        let serialized = toml::to_string(&effect).expect("serialize to TOML");
        let parsed: ParticleEffect = toml::from_str(&serialized).expect("deserialize from TOML");
        assert_eq!(parsed, effect);
    }

    #[test]
    fn particle_effect_json_round_trip() {
        let effect = sample_effect();
        let serialized = serde_json::to_string(&effect).expect("serialize to JSON");
        let parsed: ParticleEffect =
            serde_json::from_str(&serialized).expect("deserialize from JSON");
        assert_eq!(parsed, effect);
    }
}
