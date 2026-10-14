//! Upgrade a version-1 (flat, unversioned) effect document to the current
//! schema.
//!
//! Version 1 is read tolerantly, as it always was: unknown keys are ignored,
//! but each one is now reported. The upgrade is exact for everything version 2
//! can express the same way, and reports every step that changes what the
//! effect does:
//!
//! - `VelocityOverLifetime` and per-frame `InheritVelocity` used to add into
//!   the particle's velocity every frame (so their strength depended on the
//!   frame rate); they now offset the motion without accumulating.
//! - `soft_distance` was never drawn and is dropped.
//! - A repeating burst's `cycles` counted *extra* fires; it now counts every
//!   fire, so it is upgraded as `cycles + 1`.

use acacia_binary::Value;
use acacia_core::{AssetId, AssetRef};
use glam::{UVec2, Vec2, Vec3, Vec4};
use serde::Deserialize;

use super::schema::{DecodedEffect, EffectDecodeError};
use super::*;
use crate::budget::CullingConfig;
use crate::curve::{Curve, Gradient};
use crate::events::{CollisionConfig, CollisionMode, EventConfig};
use crate::lod::LodConfig;
use crate::value::{ParticleColor, ParticleValue};

/// Every key a version-1 document could carry.
const KNOWN_KEYS: &[&str] = &[
    "type",
    "spawn_rate",
    "speed_range",
    "lifetime_range",
    "max_particles",
    "shape",
    "modifiers",
    "render_mode",
    "sorting",
    "bursts",
    "soft_distance",
    "texture",
    "mesh",
    "lod",
    "events",
    "collision",
    "culling",
    "sub_emitters",
];

#[derive(Deserialize)]
struct EffectV1 {
    spawn_rate: f32,
    speed_range: (f32, f32),
    lifetime_range: (f32, f32),
    max_particles: u32,
    #[serde(default)]
    shape: ShapeV1,
    #[serde(default)]
    modifiers: Vec<ModifierV1>,
    #[serde(default)]
    render_mode: RenderMode,
    #[serde(default)]
    sorting: SortModeV1,
    #[serde(default)]
    bursts: Vec<BurstV1>,
    #[serde(default)]
    soft_distance: Option<f32>,
    #[serde(default)]
    texture: Option<AssetId>,
    #[serde(default)]
    mesh: MeshRef,
    #[serde(default)]
    lod: Option<LodConfig>,
    #[serde(default)]
    events: EventConfig,
    #[serde(default)]
    collision: CollisionV1,
    #[serde(default)]
    culling: CullingConfig,
    #[serde(default)]
    sub_emitters: Vec<SubEmitterDesc>,
}

#[derive(Deserialize, Default)]
#[serde(tag = "type")]
enum ShapeV1 {
    #[default]
    Point,
    Sphere {
        radius: f32,
    },
    Hemisphere {
        radius: f32,
    },
    Cone {
        angle: f32,
        radius: f32,
    },
    Box {
        half_extents: Vec3,
    },
    MeshSurface {
        mesh: MeshRef,
    },
    Circle {
        radius: f32,
    },
    Edge {
        length: f32,
    },
    Rectangle {
        half_extents: Vec2,
    },
}

#[derive(Deserialize)]
#[serde(tag = "type")]
enum ModifierV1 {
    Gravity {
        acceleration: Vec3,
    },
    ForceOverLifetime {
        curve: Curve<Vec3>,
    },
    VelocityOverLifetime {
        curve: Curve<Vec3>,
    },
    Noise {
        frequency: f32,
        amplitude: f32,
        octaves: u32,
        scroll_speed: f32,
    },
    LinearDrag {
        drag: f32,
    },
    LimitVelocity {
        max_speed: f32,
        damping: f32,
    },
    InheritVelocity {
        factor: f32,
        mode: InheritModeDesc,
    },
    ColorOverLifetime {
        gradient: Gradient<Vec4>,
    },
    SizeOverLifetime {
        curve: Curve<f32>,
    },
    RotationOverLifetime {
        curve: Curve<f32>,
    },
    TextureSheetAnimation {
        grid: UVec2,
        frame_curve: Curve<f32>,
        cycles: u32,
    },
}

#[derive(Deserialize, Default, PartialEq)]
enum SortModeV1 {
    #[default]
    None,
    PerEmitter,
    PerParticle,
}

#[derive(Deserialize)]
struct BurstV1 {
    time: f32,
    count: u32,
    cycles: u32,
    interval: f32,
}

fn v1_bounce() -> f32 {
    1.0
}

fn v1_layers() -> u32 {
    u32::MAX
}

#[derive(Deserialize)]
struct CollisionV1 {
    #[serde(default)]
    response: bool,
    #[serde(default = "v1_bounce")]
    bounce: f32,
    #[serde(default)]
    dampen: f32,
    #[serde(default)]
    lifetime_loss: f32,
    #[serde(default = "v1_layers")]
    layers: u32,
}

impl Default for CollisionV1 {
    fn default() -> Self {
        Self {
            response: false,
            bounce: v1_bounce(),
            dampen: 0.0,
            lifetime_loss: 0.0,
            layers: v1_layers(),
        }
    }
}

/// A `(min, max)` pair as a value: a constant when both ends agree.
fn range_value((min, max): (f32, f32)) -> ParticleValue<f32> {
    if min == max {
        ParticleValue::Constant(min)
    } else {
        ParticleValue::range(min, max)
    }
}

/// Read a version-1 document and upgrade it.
pub(super) fn migrate(value: Value) -> Result<DecodedEffect, EffectDecodeError> {
    let mut warnings: Vec<String> = value
        .as_table()
        .map(|table| {
            table
                .keys()
                .filter(|key| !KNOWN_KEYS.contains(&key.as_str()))
                .map(|key| format!("ignored unknown key `{key}`"))
                .collect()
        })
        .unwrap_or_default();
    let v1: EffectV1 =
        acacia_binary::from_value(value).map_err(|error| EffectDecodeError::Malformed {
            schema: 1,
            message: error.to_string(),
        })?;
    let effect = upgrade(v1, &mut warnings);
    Ok(DecodedEffect {
        effect,
        source_schema: 1,
        warnings,
    })
}

fn upgrade(v1: EffectV1, warnings: &mut Vec<String>) -> ParticleEffect {
    if v1.soft_distance.is_some() {
        warnings.push("`soft_distance` was never drawn and has been dropped".to_owned());
    }
    let modifiers = v1
        .modifiers
        .into_iter()
        .map(|modifier| upgrade_modifier(modifier, warnings))
        .collect();
    ParticleEffect {
        parameters: Vec::new(),
        lifecycle: LifecycleConfig {
            max_particles: v1.max_particles,
            ..LifecycleConfig::default()
        },
        emission: EmissionConfig {
            rate_over_time: ParticleValue::Constant(v1.spawn_rate),
            rate_over_distance: ParticleValue::Constant(0.0),
            bursts: v1.bursts.into_iter().map(upgrade_burst).collect(),
        },
        shape: upgrade_shape(v1.shape),
        shape_options: ShapeOptions::default(),
        initial: InitialValues {
            speed: range_value(v1.speed_range),
            lifetime: range_value(v1.lifetime_range),
            ..InitialValues::default()
        },
        modifiers,
        render: RenderConfig {
            mode: v1.render_mode,
            // Per-emitter sorting kept particles in storage order; the
            // nearest version-2 mode that still sorts the emitter is
            // oldest first.
            sort: match v1.sorting {
                SortModeV1::PerParticle => SortMode::ByDistance,
                SortModeV1::PerEmitter => SortMode::OldestFirst,
                SortModeV1::None => SortMode::None,
            },
            texture: v1.texture.map_or_else(AssetRef::nil, AssetRef::new),
            mesh: v1.mesh,
            // Version-1 ribbons always tapered to nothing at the tail.
            trail: if v1.render_mode == RenderMode::Trail {
                TrailConfig {
                    width: ParticleValue::curve(Curve::from_pairs([(0.0, 1.0), (1.0, 0.0)])),
                    ..TrailConfig::default()
                }
            } else {
                TrailConfig::default()
            },
            ..RenderConfig::default()
        },
        collision: CollisionConfig {
            mode: if v1.collision.response || v1.events.collision {
                CollisionMode::World
            } else {
                CollisionMode::None
            },
            response: v1.collision.response,
            bounce: v1.collision.bounce,
            dampen: v1.collision.dampen,
            lifetime_loss: v1.collision.lifetime_loss,
            layers: v1.collision.layers,
        },
        events: v1.events,
        lod: v1.lod,
        culling: v1.culling,
        sub_emitters: v1.sub_emitters,
    }
}

fn upgrade_burst(burst: BurstV1) -> Burst {
    // Version 1 collapsed every repeat onto one fire without a positive
    // interval; keep that by upgrading such a burst to a single fire.
    let cycles = if burst.interval > 0.0 {
        burst.cycles.saturating_add(1)
    } else {
        1
    };
    Burst {
        time: burst.time,
        count: ParticleValue::Constant(burst.count as f32),
        cycles,
        interval: burst.interval,
        probability: 1.0,
    }
}

fn upgrade_shape(shape: ShapeV1) -> EmitterShapeDesc {
    match shape {
        ShapeV1::Point => EmitterShapeDesc::Point,
        ShapeV1::Sphere { radius } => EmitterShapeDesc::Sphere { radius },
        ShapeV1::Hemisphere { radius } => EmitterShapeDesc::Hemisphere { radius },
        ShapeV1::Cone { angle, radius } => EmitterShapeDesc::Cone { angle, radius },
        ShapeV1::Box { half_extents } => EmitterShapeDesc::Box { half_extents },
        ShapeV1::MeshSurface { mesh } => EmitterShapeDesc::MeshSurface { mesh },
        ShapeV1::Circle { radius } => EmitterShapeDesc::Circle { radius },
        ShapeV1::Edge { length } => EmitterShapeDesc::Edge { length },
        ShapeV1::Rectangle { half_extents } => EmitterShapeDesc::Rectangle { half_extents },
    }
}

fn upgrade_modifier(modifier: ModifierV1, warnings: &mut Vec<String>) -> ModifierDesc {
    match modifier {
        ModifierV1::Gravity { acceleration } => GravityModifier::new(acceleration).into(),
        ModifierV1::ForceOverLifetime { curve } => {
            ForceModifier::new(ParticleValue::curve(curve)).into()
        }
        ModifierV1::VelocityOverLifetime { curve } => {
            warnings.push(
                "VelocityOverLifetime now offsets motion each frame instead of adding into the velocity"
                    .to_owned(),
            );
            VelocityModifier::new(ParticleValue::curve(curve)).into()
        }
        ModifierV1::Noise {
            frequency,
            amplitude,
            octaves,
            scroll_speed,
        } => NoiseModifier {
            amplitude: ParticleValue::Constant(amplitude),
            frequency,
            octaves,
            scroll_speed,
        }
        .into(),
        ModifierV1::LinearDrag { drag } => DragModifier::new(drag).into(),
        ModifierV1::LimitVelocity { max_speed, damping } => LimitVelocityModifier {
            max_speed: ParticleValue::Constant(max_speed),
            damping,
        }
        .into(),
        ModifierV1::InheritVelocity { factor, mode } => {
            if mode == InheritModeDesc::Current {
                warnings.push(
                    "InheritVelocity { mode = \"Current\" } now offsets motion each frame instead of adding into the velocity"
                        .to_owned(),
                );
            }
            InheritVelocityModifier {
                factor: ParticleValue::Constant(factor),
                mode,
            }
            .into()
        }
        ModifierV1::ColorOverLifetime { gradient } => {
            ColorModifier::new(ParticleColor::gradient(gradient)).into()
        }
        ModifierV1::SizeOverLifetime { curve } => {
            SizeModifier::new(ParticleValue::curve(curve)).into()
        }
        ModifierV1::RotationOverLifetime { curve } => {
            RotationModifier::new(ParticleValue::curve(curve)).into()
        }
        ModifierV1::TextureSheetAnimation {
            grid,
            frame_curve,
            cycles,
        } => TextureSheetModifier {
            grid,
            frame: ParticleValue::curve(frame_curve),
            cycles: cycles.max(1),
        }
        .into(),
    }
}
