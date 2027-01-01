//! The area lights the direct-light tests hang in front of the wall, and
//! the finishes they paint it in.

use acacia_core::Color;
use acacia_core::engine::{ToGlam, ToScript};
use std::f32::consts::PI;

use acacia_ecs::{Entity, WorldTransform3D};
use acacia_light3d::{DiscLight, RectLight};
use acacia_material::PbrMaterial;
use glam::{Quat, Vec2, Vec3};

use super::reference::{Emitter, Shape, Surface};
use super::scene::LitScene;

/// Every light's luminous power, in lumens.
const POWER: f32 = 300.0;

#[derive(Clone, Copy, Debug)]
enum Kind {
    Rect { size: Vec2 },
    Disc { radius: f32 },
}

/// An area light and where it hangs.
#[derive(Clone, Copy, Debug)]
pub(super) struct Lamp {
    pub(super) name: &'static str,
    kind: Kind,
    color: Color,
    pub(super) transform: WorldTransform3D,
}

impl Lamp {
    fn rect(&self, size: Vec2) -> RectLight {
        RectLight::default()
            .with_color(self.color)
            .unwrap()
            .with_intensity(POWER)
            .unwrap()
            .with_size(size.to_script())
            .unwrap()
            .with_casts_shadows(false)
    }

    fn disc(&self, radius: f32) -> DiscLight {
        DiscLight::default()
            .with_color(self.color)
            .unwrap()
            .with_intensity(POWER)
            .unwrap()
            .with_radius(radius)
            .unwrap()
            .with_casts_shadows(false)
    }

    pub(super) fn spawn(&self, scene: &mut LitScene) -> Entity {
        match self.kind {
            Kind::Rect { size } => scene.spawn(self.rect(size), self.transform),
            Kind::Disc { radius } => scene.spawn(self.disc(radius), self.transform),
        }
    }

    /// How far the light reaches from its centre.
    pub(super) fn range(&self) -> f32 {
        match self.kind {
            Kind::Rect { size } => self.rect(size).range(),
            Kind::Disc { radius } => self.disc(radius).range(),
        }
    }

    /// The way the light's face points.
    pub(super) fn facing(&self) -> Vec3 {
        self.transform.rotation().to_glam() * Vec3::Z
    }

    /// The lamp as the reference sees it: a Lambertian emitter of its power
    /// over its area, in the linear light of its color.
    pub(super) fn emitter(&self) -> Emitter {
        let shape = match self.kind {
            Kind::Rect { size } => Shape::Rect {
                width: f64::from(size.x),
                height: f64::from(size.y),
            },
            Kind::Disc { radius } => Shape::Disc {
                radius: f64::from(radius),
            },
        };
        Emitter {
            shape,
            position: self.transform.position().to_glam().as_dvec3(),
            rotation: self.transform.rotation().to_glam().as_dquat(),
            radiance: self.color.to_linear().to_glam().truncate().as_dvec3() * f64::from(POWER)
                / (std::f64::consts::PI * shape.area()),
        }
    }
}

pub(super) fn placed(position: Vec3, rotation: Quat) -> WorldTransform3D {
    acacia_ecs::engine::world_transform_3d(position, rotation, Vec3::ONE)
}

/// A warm rect tilted down toward the wall and a cool disc turned to the
/// side, both in front of it and facing it, and a wide rect half a metre
/// behind the camera, its centre out of view, lighting the wall past it.
pub(super) fn lamps() -> [Lamp; 3] {
    [
        Lamp {
            name: "rect",
            kind: Kind::Rect {
                size: Vec2::new(1.0, 0.5),
            },
            color: Color::new(1.0, 0.8, 0.6, 1.0),
            transform: placed(
                Vec3::new(0.3, 0.2, 1.0),
                Quat::from_rotation_x(0.3) * Quat::from_rotation_y(PI),
            ),
        },
        Lamp {
            name: "disc",
            kind: Kind::Disc { radius: 0.4 },
            color: Color::new(0.6, 0.8, 1.0, 1.0),
            transform: placed(Vec3::new(-0.4, -0.3, 0.8), Quat::from_rotation_y(PI + 0.4)),
        },
        Lamp {
            name: "rect behind the camera",
            kind: Kind::Rect {
                size: Vec2::new(2.0, 1.0),
            },
            color: Color::new(0.9, 1.0, 0.8, 1.0),
            transform: placed(Vec3::new(0.0, 0.8, 3.5), Quat::from_rotation_y(PI)),
        },
    ]
}

/// A rect in front of the wall facing the camera.
pub(super) fn turned_away() -> Lamp {
    Lamp {
        name: "rect facing away",
        kind: Kind::Rect {
            size: Vec2::new(1.0, 0.5),
        },
        color: Color::WHITE,
        transform: placed(Vec3::new(0.0, 0.0, 1.0), Quat::IDENTITY),
    }
}

/// What the wall is made of.
#[derive(Clone, Copy, Debug)]
pub(super) struct Finish {
    pub(super) name: &'static str,
    base: [f32; 3],
    metallic: f32,
    roughness: f32,
}

pub(super) const FINISHES: [Finish; 2] = [
    Finish {
        name: "rough dielectric",
        base: [0.8, 0.6, 0.4],
        metallic: 0.0,
        roughness: 0.5,
    },
    Finish {
        name: "glossy metal",
        base: [0.95, 0.75, 0.5],
        metallic: 1.0,
        roughness: 0.3,
    },
];

/// A metal smoother than any in [`FINISHES`], for the highlights of small
/// sources.
pub(super) const POLISHED_METAL: Finish = Finish {
    name: "polished metal",
    base: [0.95, 0.75, 0.5],
    metallic: 1.0,
    roughness: 0.15,
};

impl Finish {
    pub(super) fn material(&self) -> PbrMaterial {
        PbrMaterial::default()
            .with_base_color(acacia_core::Color::from_linear(
                Vec3::from_array(self.base).extend(1.0).to_script(),
            ))
            .with_metallic(self.metallic)
            .with_roughness(self.roughness)
    }

    pub(super) fn surface(&self) -> Surface {
        Surface {
            base: Vec3::from_array(self.base).as_dvec3(),
            metallic: f64::from(self.metallic),
            roughness: f64::from(self.roughness),
        }
    }
}
