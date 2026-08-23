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
//!   not depend on (keeping the data layer light); the render bridge resolves
//!   the id through the asset server and uploads the image for particle rendering.
//! - A `MeshSurface` shape stores its mesh as [`AssetRef<Mesh>`] — `Mesh` is an
//!   [`Asset`] reachable through the existing `acacia-mesh` dependency, so the
//!   id can be kept type-safe here.
//! - A [`SubEmitterDesc`] stores its child effect as [`AssetRef<ParticleEffect>`],
//!   the self-referential case: an effect names the effects its particles
//!   release. The loader registers each as a load dependency.

use acacia_core::{Asset, AssetId, AssetRef, Resource};
#[cfg(feature = "particles3d")]
use acacia_loader::Handle;
#[cfg(feature = "particles3d")]
use acacia_mesh::Mesh;
use glam::{UVec2, Vec2, Vec3, Vec4};
use serde::{Deserialize, Serialize};

use crate::budget::CullingConfig;
use crate::buffer::ParticleVec;
use crate::curve::{Curve, Gradient, Lerp};
use crate::events::{CollisionConfig, EventConfig};
use crate::lod::LodConfig;
use crate::modifier::{InheritMode, Modifier};
use crate::shape::EmitterShape2D;
#[cfg(feature = "particles3d")]
use crate::shape::EmitterShape3D;
use crate::sub_emitter::SubEmitterEvent;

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
    #[cfg(feature = "particles3d")]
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
    #[cfg(feature = "particles3d")]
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
            | EmitterShapeDesc::Box { .. } => EmitterShape2D::Point,
            #[cfg(feature = "particles3d")]
            EmitterShapeDesc::MeshSurface { .. } => EmitterShape2D::Point,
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

/// Particles released per firing when a document omits `count`.
fn default_sub_emitter_count() -> u32 {
    1
}

/// One child effect an effect's particles release, and what fires it.
///
/// Listed in [`ParticleEffect::sub_emitters`]. Each entry is independent: the
/// same child effect may appear twice under different events, and several
/// children may share one event. See [`crate::sub_emitter`] for the runtime
/// side (spawn basis, one-level chain limit).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubEmitterDesc {
    /// The parent-particle event that fires this child.
    pub event: SubEmitterEventDesc,
    /// The child effect released at the firing particle. Resolved through the
    /// [`AssetServer`](acacia_loader::AssetServer) like any other reference;
    /// an unresolved child releases nothing (and never blocks the parent).
    pub effect: AssetRef<ParticleEffect>,
    /// How many child particles one firing releases. Defaults to 1; the child
    /// effect's own `max_particles` still caps the live child population.
    #[serde(default = "default_sub_emitter_count")]
    pub count: u32,
}

impl Default for SubEmitterDesc {
    fn default() -> Self {
        Self {
            event: SubEmitterEventDesc::Death,
            effect: AssetRef::nil(),
            count: default_sub_emitter_count(),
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
/// backend is chosen per-emitter on the [`crate::emitter::ParticleSystem3D`]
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
    /// Mesh instanced once per particle by [`RenderMode::Mesh`]. Nil (the
    /// default) means the effect authored none, and a `Mesh` effect without one
    /// has nothing to instance — the render prep warns and draws billboards
    /// rather than silently rendering nothing.
    ///
    /// Typed as [`AssetRef<Mesh>`] for the same reason the `MeshSurface` shape
    /// is: `Mesh` is reachable through the `acacia-mesh` dependency the 3D
    /// feature already pulls in. The loader registers it as a load dependency.
    #[cfg(feature = "particles3d")]
    #[serde(default)]
    pub mesh: AssetRef<Mesh>,
    /// Optional distance LOD configuration. `None` (default) disables LOD: the
    /// emitter always spawns at the full rate. See [`LodConfig`] and
    /// [`crate::lod::lod_spawn_scale`].
    #[serde(default)]
    pub lod: Option<LodConfig>,
    /// Per-emitter particle event opt-in (death / collision). Defaults to
    /// all-off (zero overhead). See [`EventConfig`].
    #[serde(default)]
    pub events: EventConfig,
    /// Swept collision query and contact response (bounce / dampen / lifetime
    /// loss) plus the layer mask both the response and
    /// [`EventConfig::collision`] query under. Defaults to response-off. See
    /// [`CollisionConfig`].
    #[serde(default)]
    pub collision: CollisionConfig,
    /// Frustum-culling behavior (off-screen simulation toggle). Defaults to
    /// simulating while culled. See [`CullingConfig`].
    #[serde(default)]
    pub culling: CullingConfig,
    /// Child effects this effect's particles release, and what fires each.
    /// Empty (the default) means no sub-emitters and zero extra per-step work.
    ///
    /// Only the CPU backend releases children; see [`crate::sub_emitter`].
    #[serde(default)]
    pub sub_emitters: Vec<SubEmitterDesc>,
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
            #[cfg(feature = "particles3d")]
            mesh: AssetRef::nil(),
            lod: None,
            events: EventConfig::default(),
            collision: CollisionConfig::default(),
            culling: CullingConfig::default(),
            sub_emitters: Vec::new(),
        }
    }
}

impl ParticleEffect {
    /// Build the runtime 3D modifier list from the stored descriptors.
    #[cfg(feature = "particles3d")]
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
impl Asset for ParticleEffect {
    const TYPE_NAME: &'static str = "acacia.vfx.particleeffect";
}

#[cfg(test)]
#[path = "tests/effect/mod.rs"]
mod tests;
