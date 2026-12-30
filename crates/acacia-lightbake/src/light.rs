//! The analytic lights, in the renderer's units and with its falloff
//! (`shaders/pbr/shading/punctual.wgsl`), so baked bounce light agrees with the
//! direct light the renderer shades.

use std::f32::consts::PI;

use glam::Vec3;

use crate::sampling::{uniform_cone, unit_and_length, unit_disc};

/// The renderer's guard against dividing by zero.
const EPSILON: f32 = 1e-6;

/// A light that shines on the bake's surfaces.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BakeLight {
    /// A distant light such as the sun.
    Directional {
        /// The unit direction the light travels in.
        direction: Vec3,
        /// Linear colour, multiplied with the illuminance.
        color: Vec3,
        /// Illuminance in lux on a surface facing the light.
        illuminance: f32,
        /// The source's angular diameter in radians; shadows soften with it.
        angular_diameter: f32,
    },
    /// A light shining equally in all directions from `position`.
    Point {
        position: Vec3,
        color: Vec3,
        /// Luminous intensity in candela.
        intensity: f32,
        /// Distance in metres at which the light fades out. Zero applies no
        /// distance falloff at all, as the renderer does.
        range: f32,
        /// The source's radius in metres; shadows soften with it.
        radius: f32,
    },
    /// A point light limited to a cone.
    Spot {
        position: Vec3,
        /// The unit direction the cone points in.
        direction: Vec3,
        color: Vec3,
        /// Luminous intensity in candela.
        intensity: f32,
        /// As the point light's `range`.
        range: f32,
        /// The cosine of the angle inside which the light is at full strength.
        cos_inner: f32,
        /// The cosine of the angle outside which the light is off.
        cos_outer: f32,
        radius: f32,
    },
    /// A one-sided rectangle emitting along `half_u x half_v`.
    Rect {
        center: Vec3,
        /// Half the rectangle's first edge.
        half_u: Vec3,
        /// Half the rectangle's second edge.
        half_v: Vec3,
        color: Vec3,
        /// Luminance in cd/m².
        luminance: f32,
    },
    /// A one-sided disc emitting along `normal`.
    Disc {
        center: Vec3,
        /// The unit direction the disc faces.
        normal: Vec3,
        radius: f32,
        color: Vec3,
        /// Luminance in cd/m².
        luminance: f32,
    },
}

/// A light's contribution to one shading point, before visibility.
#[derive(Debug, Clone, Copy)]
pub(crate) struct LightSample {
    /// Unit direction from the shading point towards the sampled source point.
    pub(crate) direction: Vec3,
    /// Distance to the sampled source point; infinite for a directional light.
    pub(crate) distance: f32,
    /// Irradiance on the surface if the source point is visible, including
    /// the cosine at the surface.
    pub(crate) irradiance: Vec3,
}

impl BakeLight {
    /// Whether sampling this light varies across `u` (area lights and soft
    /// punctual lights) or is a single point direction.
    pub(crate) fn is_extended(&self) -> bool {
        match *self {
            Self::Directional { angular_diameter, .. } => angular_diameter > 0.0,
            Self::Point { radius, .. } | Self::Spot { radius, .. } => radius > 0.0,
            Self::Rect { .. } | Self::Disc { .. } => true,
        }
    }

    /// Sample the light's un-cosined incident flux arriving at `point` from
    /// any direction on the sphere, for direct projection onto [`crate::ShL1`].
    pub(crate) fn sample_direct(&self, point: Vec3, u: [f32; 2]) -> Option<LightSample> {
        match *self {
            Self::Directional {
                direction,
                color,
                illuminance,
                angular_diameter,
            } => {
                let axis = (-direction).try_normalize()?;
                let to_light = uniform_cone(axis, (angular_diameter * 0.5).cos(), u);
                Some(LightSample {
                    direction: to_light,
                    distance: f32::INFINITY,
                    irradiance: color * illuminance,
                })
            }
            Self::Point {
                position,
                color,
                intensity,
                range,
                radius,
            } => {
                let (to_light, distance) = unit_and_length(position - point)?;
                let irradiance = color * (intensity * distance_attenuation(distance, range));
                sphere_source(point, position, radius, to_light, irradiance, u)
            }
            Self::Spot {
                position,
                direction,
                color,
                intensity,
                range,
                cos_inner,
                cos_outer,
                radius,
            } => {
                let (to_light, distance) = unit_and_length(position - point)?;
                let cone = spot_attenuation((-to_light).dot(direction), cos_inner, cos_outer);
                if cone <= 0.0 {
                    return None;
                }
                let attenuation = distance_attenuation(distance, range) * cone;
                let irradiance = color * (intensity * attenuation);
                sphere_source(point, position, radius, to_light, irradiance, u)
            }
            Self::Rect {
                center,
                half_u,
                half_v,
                color,
                luminance,
            } => {
                let cross = half_u.cross(half_v);
                let light_normal = cross.try_normalize()?;
                let source = center + half_u * (2.0 * u[0] - 1.0) + half_v * (2.0 * u[1] - 1.0);
                let area = 4.0 * cross.length();
                area_direct_source(point, source, light_normal, area, color * luminance)
            }
            Self::Disc {
                center,
                normal: light_normal,
                radius,
                color,
                luminance,
            } => {
                let (tangent, bitangent) = light_normal.any_orthonormal_pair();
                let offset = unit_disc(u) * radius;
                let source = center + tangent * offset.x + bitangent * offset.y;
                let area = PI * radius * radius;
                area_direct_source(point, source, light_normal, area, color * luminance)
            }
        }
    }

    /// Sample the light from `point` on a surface facing the unit `normal`.
    /// `None` when the light cannot reach that side of the surface.
    pub(crate) fn sample(&self, point: Vec3, normal: Vec3, u: [f32; 2]) -> Option<LightSample> {
        match *self {
            Self::Directional {
                direction,
                color,
                illuminance,
                angular_diameter,
            } => {
                let axis = (-direction).try_normalize()?;
                let to_light = uniform_cone(axis, (angular_diameter * 0.5).cos(), u);
                let cos = normal.dot(to_light);
                (cos > 0.0).then(|| LightSample {
                    direction: to_light,
                    distance: f32::INFINITY,
                    irradiance: color * (illuminance * cos),
                })
            }
            Self::Point {
                position,
                color,
                intensity,
                range,
                radius,
            } => {
                let (to_light, distance) = unit_and_length(position - point)?;
                let cos = normal.dot(to_light);
                if cos <= 0.0 {
                    return None;
                }
                let irradiance = color * (intensity * distance_attenuation(distance, range) * cos);
                sphere_source(point, position, radius, to_light, irradiance, u)
            }
            Self::Spot {
                position,
                direction,
                color,
                intensity,
                range,
                cos_inner,
                cos_outer,
                radius,
            } => {
                let (to_light, distance) = unit_and_length(position - point)?;
                let cos = normal.dot(to_light);
                let cone = spot_attenuation((-to_light).dot(direction), cos_inner, cos_outer);
                if cos <= 0.0 || cone <= 0.0 {
                    return None;
                }
                let attenuation = distance_attenuation(distance, range) * cone;
                let irradiance = color * (intensity * attenuation * cos);
                sphere_source(point, position, radius, to_light, irradiance, u)
            }
            Self::Rect {
                center,
                half_u,
                half_v,
                color,
                luminance,
            } => {
                let cross = half_u.cross(half_v);
                let light_normal = cross.try_normalize()?;
                let source = center + half_u * (2.0 * u[0] - 1.0) + half_v * (2.0 * u[1] - 1.0);
                let area = 4.0 * cross.length();
                area_source(point, normal, source, light_normal, area, color * luminance)
            }
            Self::Disc {
                center,
                normal: light_normal,
                radius,
                color,
                luminance,
            } => {
                let (tangent, bitangent) = light_normal.any_orthonormal_pair();
                let offset = unit_disc(u) * radius;
                let source = center + tangent * offset.x + bitangent * offset.y;
                let area = PI * radius * radius;
                area_source(point, normal, source, light_normal, area, color * luminance)
            }
        }
    }
}

/// The renderer's smooth range window over inverse-square falloff.
pub(crate) fn distance_attenuation(distance: f32, range: f32) -> f32 {
    if range <= 0.0 {
        return 1.0;
    }
    let ratio2 = (distance / range) * (distance / range);
    let falloff = (1.0 - ratio2 * ratio2).clamp(0.0, 1.0);
    falloff * falloff / (distance * distance).max(EPSILON)
}

/// The renderer's spot cone falloff.
pub(crate) fn spot_attenuation(cos_angle: f32, cos_inner: f32, cos_outer: f32) -> f32 {
    ((cos_angle - cos_outer) / (cos_inner - cos_outer).max(EPSILON)).clamp(0.0, 1.0)
}

/// Aim the shadow ray at a random point of a sphere source's silhouette, so
/// its shadows soften with its radius; the irradiance stays the point
/// light's.
fn sphere_source(
    point: Vec3,
    position: Vec3,
    radius: f32,
    to_light: Vec3,
    irradiance: Vec3,
    u: [f32; 2],
) -> Option<LightSample> {
    let (tangent, bitangent) = to_light.any_orthonormal_pair();
    let offset = unit_disc(u) * radius.max(0.0);
    let source = position + tangent * offset.x + bitangent * offset.y;
    let (direction, distance) = unit_and_length(source - point)?;
    Some(LightSample {
        direction,
        distance,
        irradiance,
    })
}

/// One direct sample of a one-sided Lambertian emitter of `area` with uniform
/// `radiance`, without surface cosine weighting.
fn area_direct_source(point: Vec3, source: Vec3, light_normal: Vec3, area: f32, radiance: Vec3) -> Option<LightSample> {
    let (direction, distance) = unit_and_length(source - point)?;
    let cos_light = -light_normal.dot(direction);
    if cos_light <= 0.0 {
        return None;
    }
    Some(LightSample {
        direction,
        distance,
        irradiance: radiance * (cos_light * area / (distance * distance)),
    })
}

/// One sample of a one-sided Lambertian emitter of `area` with uniform
/// `radiance`, drawn uniformly over its area.
fn area_source(
    point: Vec3,
    normal: Vec3,
    source: Vec3,
    light_normal: Vec3,
    area: f32,
    radiance: Vec3,
) -> Option<LightSample> {
    let (direction, distance) = unit_and_length(source - point)?;
    let cos_surface = normal.dot(direction);
    let cos_light = -light_normal.dot(direction);
    if cos_surface <= 0.0 || cos_light <= 0.0 {
        return None;
    }
    Some(LightSample {
        direction,
        distance,
        irradiance: radiance * (cos_surface * cos_light * area / (distance * distance)),
    })
}

#[cfg(test)]
#[path = "tests/light/mod.rs"]
mod tests;
