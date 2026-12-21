//! What keeps a rigid body afloat: the water it displaces and the drag the
//! water puts on it.

use std::fmt;

use acacia_ecs::Component;
use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};

use crate::WaterSurfaces;

/// The most columns a [`Buoyancy`] box is cut into along each side.
pub const MAX_BUOYANCY_RESOLUTION: u32 = 8;

/// Floats a rigid body on the world's water.
///
/// The body displaces water as a box in its own frame, cut into
/// [`resolution`](Self::resolution) by `resolution` columns along the body's
/// Y. Each column pushes up with the weight of the water it holds below the
/// surface over it, at the centre of that water, so a body rides the waves
/// under it and rights itself when it heels. The water drags on each column
/// as it moves through it. The water itself stands still: currents and the
/// water's own motion in the waves do not carry the body.
///
/// The box is metres in the body's frame, as its colliders are, so the
/// entity's scale does not apply. Only a dynamic body is moved.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Component)]
#[component(name = "Buoyancy", enableable)]
#[serde(try_from = "BuoyancyFields")]
pub struct Buoyancy {
    /// Centre of the box that displaces water, m in the body's frame.
    pub(crate) center: Vec3,
    /// Size of the box along the body's X, Y and Z, m.
    pub(crate) size: Vec3,
    /// Columns the box is cut into along each of the body's X and Z, from 1
    /// to [`MAX_BUOYANCY_RESOLUTION`]. More columns follow shorter waves.
    pub(crate) resolution: u32,
    /// Density of the water the body displaces, kg/m^3.
    pub(crate) water_density: f32,
    /// How fast the water slows the body, 1/s: fully submerged and left
    /// alone, its speed through the water falls by a factor of e every
    /// `1 / drag` seconds.
    pub(crate) drag: f32,
}

impl Default for Buoyancy {
    fn default() -> Self {
        Self {
            center: Vec3::ZERO,
            size: Vec3::ONE,
            resolution: 2,
            water_density: 1000.0,
            drag: 1.0,
        }
    }
}

/// A [`Buoyancy`] field outside the values the water accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidBuoyancy {
    /// The offending field.
    pub field: &'static str,
    /// What the field must be.
    pub requirement: &'static str,
}

impl fmt::Display for InvalidBuoyancy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Buoyancy {} must be {}", self.field, self.requirement)
    }
}

impl std::error::Error for InvalidBuoyancy {}

/// A rigid body as a fixed step starts, in world space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FloatingBody {
    /// The body's origin, m.
    pub position: Vec3,
    /// The body's orientation.
    pub rotation: Quat,
    /// The body's centre of mass, m.
    pub center_of_mass: Vec3,
    /// Linear velocity, m/s.
    pub velocity: Vec3,
    /// Angular velocity, rad/s.
    pub angular_velocity: Vec3,
    /// Mass, kg.
    pub mass: f32,
}

/// One push the water gives a body over a fixed step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WaterPush {
    /// The impulse, N s, world.
    pub impulse: Vec3,
    /// Where it acts, world m.
    pub point: Vec3,
}

impl Buoyancy {
    pub fn center(&self) -> Vec3 {
        self.center
    }

    pub fn set_center(&mut self, center: Vec3) -> Result<(), InvalidBuoyancy> {
        if !center.is_finite() {
            return Err(InvalidBuoyancy {
                field: "center",
                requirement: "finite",
            });
        }
        self.center = center;
        Ok(())
    }

    pub fn with_center(mut self, center: Vec3) -> Result<Self, InvalidBuoyancy> {
        self.set_center(center)?;
        Ok(self)
    }

    pub fn size(&self) -> Vec3 {
        self.size
    }

    pub fn set_size(&mut self, size: Vec3) -> Result<(), InvalidBuoyancy> {
        if !size.is_finite() || size.min_element() <= 0.0 {
            return Err(InvalidBuoyancy {
                field: "size",
                requirement: "finite and greater than zero",
            });
        }
        self.size = size;
        Ok(())
    }

    pub fn with_size(mut self, size: Vec3) -> Result<Self, InvalidBuoyancy> {
        self.set_size(size)?;
        Ok(self)
    }

    pub fn resolution(&self) -> u32 {
        self.resolution
    }

    pub fn set_resolution(&mut self, resolution: u32) -> Result<(), InvalidBuoyancy> {
        if !(1..=MAX_BUOYANCY_RESOLUTION).contains(&resolution) {
            return Err(InvalidBuoyancy {
                field: "resolution",
                requirement: "between 1 and 8",
            });
        }
        self.resolution = resolution;
        Ok(())
    }

    pub fn with_resolution(mut self, resolution: u32) -> Result<Self, InvalidBuoyancy> {
        self.set_resolution(resolution)?;
        Ok(self)
    }

    pub fn water_density(&self) -> f32 {
        self.water_density
    }

    pub fn set_water_density(&mut self, water_density: f32) -> Result<(), InvalidBuoyancy> {
        if !water_density.is_finite() || water_density < 0.0 {
            return Err(InvalidBuoyancy {
                field: "water_density",
                requirement: "finite and non-negative",
            });
        }
        self.water_density = water_density;
        Ok(())
    }

    pub fn with_water_density(mut self, water_density: f32) -> Result<Self, InvalidBuoyancy> {
        self.set_water_density(water_density)?;
        Ok(self)
    }

    pub fn drag(&self) -> f32 {
        self.drag
    }

    pub fn set_drag(&mut self, drag: f32) -> Result<(), InvalidBuoyancy> {
        if !drag.is_finite() || drag < 0.0 {
            return Err(InvalidBuoyancy {
                field: "drag",
                requirement: "finite and non-negative",
            });
        }
        self.drag = drag;
        Ok(())
    }

    pub fn with_drag(mut self, drag: f32) -> Result<Self, InvalidBuoyancy> {
        self.set_drag(drag)?;
        Ok(self)
    }

    /// Check every field against what the water accepts.
    pub(crate) fn validate_fields(&self) -> Result<(), InvalidBuoyancy> {
        let fail = |field, requirement| Err(InvalidBuoyancy { field, requirement });
        if !self.center.is_finite() {
            return fail("center", "finite");
        }
        if !self.size.is_finite() || self.size.min_element() <= 0.0 {
            return fail("size", "finite and greater than zero");
        }
        if !(1..=MAX_BUOYANCY_RESOLUTION).contains(&self.resolution) {
            return fail("resolution", "between 1 and 8");
        }
        for (field, value) in [("water_density", self.water_density), ("drag", self.drag)] {
            if !value.is_finite() || value < 0.0 {
                return fail(field, "finite and non-negative");
            }
        }
        Ok(())
    }

    /// The volume of water the body displaces fully submerged, m^3.
    pub fn volume(&self) -> f32 {
        self.size.x * self.size.y * self.size.z
    }

    /// What the water does to `body` over a step of `dt` s under `gravity`
    /// m/s^2: one push for each column with water over its lower end.
    pub(crate) fn compute_pushes(&self, body: &FloatingBody, water: &WaterSurfaces, gravity: Vec3, dt: f32) -> Vec<WaterPush> {
        let side = self.resolution.clamp(1, MAX_BUOYANCY_RESOLUTION);
        let columns = (side * side) as f32;
        let column_volume = self.volume() / columns;
        let column_mass = body.mass / columns;
        let half_height = Vec3::new(0.0, self.size.y * 0.5, 0.0);
        let across = |index: u32, size: f32| size * ((index as f32 + 0.5) / side as f32 - 0.5);

        let mut pushes = Vec::with_capacity((side * side) as usize);
        for i in 0..side {
            for j in 0..side {
                let axis = self.center + Vec3::new(across(i, self.size.x), 0.0, across(j, self.size.z));
                let foot = body.position + body.rotation * (axis - half_height);
                let head = body.position + body.rotation * (axis + half_height);
                let Some((fraction, centre)) = submerged(foot, head, water) else {
                    continue;
                };
                let lift = -gravity * (self.water_density * column_volume * fraction * dt);
                let velocity = body.velocity + body.angular_velocity.cross(centre - body.center_of_mass);
                let slowing = 1.0 - (-self.drag * fraction * dt).exp();
                let drag = -velocity * (column_mass * slowing);
                pushes.push(WaterPush {
                    impulse: lift + drag,
                    point: centre,
                });
            }
        }
        pushes
    }
}

/// How much of the column from `a` to `b` is below the water over it, and
/// the centre of that part, or `None` where the column is dry.
fn submerged(a: Vec3, b: Vec3, water: &WaterSurfaces) -> Option<(f32, Vec3)> {
    let (low, high) = if a.y <= b.y { (a, b) } else { (b, a) };
    let surface = water.sample((low + high) * 0.5)?.height;
    let rise = high.y - low.y;
    let fraction = if rise > f32::EPSILON {
        ((surface - low.y) / rise).clamp(0.0, 1.0)
    } else if surface >= low.y {
        1.0
    } else {
        0.0
    };
    (fraction > 0.0).then(|| (fraction, low + (high - low) * (fraction * 0.5)))
}

/// The serialized form, defaulting each missing field and validated on the
/// way in, so a scene cannot load a body the water rejects.
#[derive(Deserialize)]
#[serde(default)]
struct BuoyancyFields {
    center: Vec3,
    size: Vec3,
    resolution: u32,
    water_density: f32,
    drag: f32,
}

impl Default for BuoyancyFields {
    fn default() -> Self {
        let Buoyancy {
            center,
            size,
            resolution,
            water_density,
            drag,
        } = Buoyancy::default();
        Self {
            center,
            size,
            resolution,
            water_density,
            drag,
        }
    }
}

impl TryFrom<BuoyancyFields> for Buoyancy {
    type Error = InvalidBuoyancy;

    fn try_from(fields: BuoyancyFields) -> Result<Self, Self::Error> {
        let buoyancy = Self {
            center: fields.center,
            size: fields.size,
            resolution: fields.resolution,
            water_density: fields.water_density,
            drag: fields.drag,
        };
        buoyancy.validate_fields()?;
        Ok(buoyancy)
    }
}

#[cfg(test)]
#[path = "tests/buoyancy/mod.rs"]
mod tests;
