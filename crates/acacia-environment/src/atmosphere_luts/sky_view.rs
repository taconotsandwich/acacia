//! What the sky-view table of one view is built from: where the view is in
//! the atmosphere and the lights the atmosphere scatters, in the view's
//! pre-exposed luminance; and what the environment the scene is lit by is
//! captured from.

use acacia_core::Entity;
use acacia_core::engine::ToGlam;
use acacia_ecs::{Active, World, WorldTransform3D};
use acacia_light3d::{AtmosphereLight, DirectionalLight3D};
use acacia_render::CurrentRenderCamera;
use acacia_render::camera::CurrentRenderCameraOutput;
use glam::Vec3;

use crate::Atmosphere;

/// A light the sky is lit by, and its disc in the sky. Matches `SkyLight`
/// in `shaders/sky/atmosphere.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct GpuSkyLight {
    /// The unit direction towards the light.
    direction: [f32; 3],
    /// The cosine of the disc's angular radius.
    disc_cosine: f32,
    /// The light's illuminance above the atmosphere, in lux times the
    /// view's pre-exposure; zero where there is no light.
    illuminance: [f32; 3],
    /// The solid angle the disc covers, in steradians; zero for no disc.
    disc_solid_angle: f32,
}

impl GpuSkyLight {
    /// A light without a disc.
    pub(crate) fn new(direction: Vec3, illuminance: Vec3) -> Self {
        Self {
            direction: direction.to_array(),
            disc_cosine: 1.0,
            illuminance: illuminance.to_array(),
            disc_solid_angle: 0.0,
        }
    }

    /// This light with a disc `angular_diameter` radians across, or none
    /// when that is not an angle between 0 and 2*PI radians.
    pub(crate) fn with_disc(self, angular_diameter: f32) -> Self {
        if !(angular_diameter > 0.0 && angular_diameter < std::f32::consts::TAU) {
            return self;
        }
        let radius = 0.5 * angular_diameter;
        let half_sine = (0.5 * radius).sin();
        Self {
            disc_cosine: radius.cos(),
            // 2 pi (1 - cos r), which keeps its digits for small discs.
            disc_solid_angle: 4.0 * std::f32::consts::PI * half_sine * half_sine,
            ..self
        }
    }

    /// This light without its disc.
    fn without_disc(self) -> Self {
        Self::new(self.direction.into(), self.illuminance.into())
    }

    pub(crate) fn direction(&self) -> Vec3 {
        Vec3::from_array(self.direction)
    }

    pub(crate) fn illuminance(&self) -> Vec3 {
        Vec3::from_array(self.illuminance)
    }

    /// The cosine of the disc's angular radius and the solid angle it
    /// covers.
    #[cfg(test)]
    pub(crate) fn disc(&self) -> (f32, f32) {
        (self.disc_cosine, self.disc_solid_angle)
    }
}

/// One view's sky inputs. Matches `SkyView` in
/// `shaders/sky/atmosphere.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct GpuSkyView {
    /// The primary atmosphere light, then the secondary.
    pub(crate) lights: [GpuSkyLight; 2],
    /// The view's distance from the planet's centre, in km.
    pub(crate) radius: f32,
    _pad: [f32; 3],
}

const _: () = assert!(std::mem::size_of::<GpuSkyView>() == 80);

impl GpuSkyView {
    pub(crate) fn new(radius: f32, lights: [GpuSkyLight; 2]) -> Self {
        Self {
            lights,
            radius,
            _pad: [0.0; 3],
        }
    }
}

/// The sky-view inputs of the view being rendered under `atmosphere`, or
/// `None` when the output has no camera with a place in the world.
pub(crate) fn sky_view(world: &World, atmosphere: &Atmosphere) -> Option<GpuSkyView> {
    let camera = world.get_resource::<CurrentRenderCamera>()?.entity?;
    let position = world.get_component::<WorldTransform3D>(camera)?.position();
    let pre_exposure = world
        .get_resource::<CurrentRenderCameraOutput>()
        .map_or(1.0, |output| output.pre_exposure);
    Some(GpuSkyView::new(view_radius(atmosphere, position.y)?, {
        let lights = atmosphere_lights(world, pre_exposure);
        if world
            .get_resource::<CurrentRenderCameraOutput>()
            .is_some_and(|output| output.capture)
        {
            lights.map(GpuSkyLight::without_disc)
        } else {
            lights
        }
    }))
}

/// What the environment the scene is lit by is captured from under
/// `atmosphere`: the sky seen from the world's origin, one cube for every
/// view, in luminance without pre-exposure, which lighting applies. The
/// lights' discs are left out; the scene's direct lighting carries them.
pub(crate) fn capture_view(world: &World, atmosphere: &Atmosphere) -> Option<GpuSkyView> {
    Some(GpuSkyView::new(
        view_radius(atmosphere, 0.0)?,
        atmosphere_lights(world, 1.0).map(GpuSkyLight::without_disc),
    ))
}

/// The distance from the planet's centre of a view at `y` in the world,
/// kept inside the atmosphere: a little above the ground, so its rays do not
/// start in it, and at most at the top.
fn view_radius(atmosphere: &Atmosphere, y: f32) -> Option<f32> {
    let altitude = atmosphere.altitude(y);
    if !altitude.is_finite() {
        return None;
    }
    let thickness = atmosphere.thickness;
    Some(atmosphere.planet_radius + altitude.clamp(0.01_f32.min(0.5 * thickness), thickness))
}

/// The atmosphere's lights: of the enabled directional lights with finite
/// values, the lowest entity of each atmosphere role, the primary first,
/// each with its disc. A role no light takes stays dark.
pub(crate) fn atmosphere_lights(world: &World, pre_exposure: f32) -> [GpuSkyLight; 2] {
    atmosphere_light_slots(world, pre_exposure).map(|slot| slot.map(|(_, light)| light).unwrap_or_default())
}

pub(crate) fn atmosphere_light_slots(world: &World, pre_exposure: f32) -> [Option<(Entity, GpuSkyLight)>; 2] {
    let mut slots: [Option<(Entity, GpuSkyLight)>; 2] = [None, None];
    world.query_each::<(Entity, &DirectionalLight3D, &WorldTransform3D), Active, ()>(|(entity, light, transform)| {
        let slot = match light.atmosphere_light() {
            AtmosphereLight::None => return,
            AtmosphereLight::Primary => &mut slots[0],
            AtmosphereLight::Secondary => &mut slots[1],
        };
        // The light travels along its +Z.
        let direction = -(transform.rotation().to_glam() * Vec3::Z).normalize();
        let color = acacia_light3d::engine::linear_light_color(
            light.color(),
            light.use_color_temperature(),
            light.color_temperature(),
        )
        .max(Vec3::ZERO);
        let illuminance = color * light.intensity().max(0.0) * pre_exposure;
        if !direction.is_finite() || !illuminance.is_finite() {
            return;
        }
        if slot.is_none_or(|(lowest, _)| entity < lowest) {
            let light = GpuSkyLight::new(direction, illuminance).with_disc(light.angular_diameter());
            *slot = Some((entity, light));
        }
    });
    slots
}
