//! The shapes of the world's lights, and the handles the selected point or
//! spot light gives the view to drag its range and cone with.
//!
//! A point light draws the sphere its range reaches as three great circles
//! and the circle facing the view. A spot light draws its cone out to the
//! range: four side lines to the outer-angle circle, and the inner-angle
//! circle dashed and dimmer. A directional light draws a small disc facing
//! where it shines, with parallel rays. Area lights draw their outline at
//! their authored size and the way they face.

use acacia_core::engine::ToGlam;
use std::f32::consts::TAU;

use acacia_core::Entity;
use acacia_ecs::{Active, World, WorldTransform3D};
use acacia_editor_host::world_view::extensions::WorldViewGuidePainter;
use acacia_editor_host::world_view::geometry::{self, CIRCLE_SEGMENTS};
use acacia_editor_host::world_view::light_handles::{LightDrag, LightHandle};
use acacia_editor_theme::viewport::{rgba_u8, with_alpha};
use acacia_light3d::{DirectionalLight3D, DiscLight, PointLight3D, RectLight, SpotLight3D};
use glam::{Mat4, Quat, Vec3};

use super::GuideView;

/// Radius of a directional light's disc, half a metre across.
const DIRECTIONAL_DISC_RADIUS: f32 = 0.25;
/// How many rays a directional light draws from its disc's rim, and their
/// length in metres.
const DIRECTIONAL_RAYS: usize = 8;
const DIRECTIONAL_RAY_LENGTH: f32 = 1.0;
/// Opacity of a spot light's inner-angle circle.
const SPOT_INNER_ALPHA: f32 = 0.45;
/// Length of the line from an area light toward where it shines.
const AREA_DIRECTION_LENGTH: f32 = 0.8;
/// The shortest range a handle drags a light to.
const MIN_RANGE: f32 = 0.01;
/// The widest half-angle a handle opens a spot light's cone to, 89 degrees:
/// at a right angle the cone's rim runs off to infinity.
const MAX_SPOT_ANGLE: f32 = 1.553_343;

/// The world-space frame a light draws in: where it sits, and its right, up
/// and forward (local +Z, where it shines) directions.
#[derive(Clone, Copy)]
struct Frame {
    position: Vec3,
    right: Vec3,
    up: Vec3,
    forward: Vec3,
}

impl Frame {
    fn of(transform: &WorldTransform3D) -> Self {
        Self {
            position: transform.position().to_glam(),
            right: transform.rotation().to_glam() * Vec3::X,
            up: transform.rotation().to_glam() * Vec3::Y,
            forward: transform.rotation().to_glam() * Vec3::Z,
        }
    }
}

/// The radius of a spot light's cone where it ends, `range` along its axis,
/// for the half-angle `angle`.
fn cone_radius(range: f32, angle: f32) -> f32 {
    range * angle.clamp(0.0, MAX_SPOT_ANGLE).tan()
}

pub(super) fn draw(view: &GuideView<'_>, painter: &mut dyn WorldViewGuidePainter) {
    let world = view.world;
    let view_proj = view.view_proj;
    let color = |entity| view.color(entity);
    let frame_of = |entity| {
        world
            .get_component::<WorldTransform3D>(entity)
            .map(|transform| *transform)
    };

    world.for_each_instance::<PointLight3D>(Active, |entity, light| {
        let Some(transform) = frame_of(entity) else {
            return;
        };
        let color = color(entity);
        point_light(
            transform.position().to_glam(),
            transform.rotation().to_glam(),
            light.range(),
            view_proj,
            &mut |from, to| painter.segment_3d(from, to, color),
        );
    });

    world.for_each_instance::<SpotLight3D>(Active, |entity, light| {
        let Some(transform) = frame_of(entity) else {
            return;
        };
        let color = color(entity);
        let inner = rgba_u8(with_alpha(view.palette.guide(view.selected(entity)), SPOT_INNER_ALPHA));
        let frame = Frame::of(&transform);
        spot_cone(frame, light.range(), light.outer_angle(), &mut |from, to| {
            painter.segment_3d(from, to, color)
        });
        spot_inner_circle(frame, light.range(), light.inner_angle(), &mut |from, to| {
            painter.segment_3d(from, to, inner)
        });
    });

    world.for_each_instance::<DirectionalLight3D>(Active, |entity, _light| {
        let Some(transform) = frame_of(entity) else {
            return;
        };
        let color = color(entity);
        directional_light(Frame::of(&transform), &mut |from, to| {
            painter.segment_3d(from, to, color)
        });
    });

    // An area light emits from its outline's front face, its +Z; the light
    // takes its size from the component, not the node's scale.
    world.for_each_instance::<RectLight>(Active, |entity, light| {
        let Some(transform) = frame_of(entity) else {
            return;
        };
        let color = color(entity);
        let mut segment = |from, to| painter.segment_3d(from, to, color);
        geometry::wire_rect(
            transform.position().to_glam(),
            transform.rotation().to_glam(),
            light.size().to_glam(),
            &mut segment,
        );
        area_direction(Frame::of(&transform), &mut segment);
    });
    world.for_each_instance::<DiscLight>(Active, |entity, light| {
        let Some(transform) = frame_of(entity) else {
            return;
        };
        let color = color(entity);
        let mut segment = |from, to| painter.segment_3d(from, to, color);
        let frame = Frame::of(&transform);
        geometry::wire_disc(frame.position, frame.forward, light.radius(), &mut segment);
        area_direction(frame, &mut segment);
    });
}

/// The sphere a point light at `center` reaches, `range` away: its three
/// great circles turned with the light, and the circle facing the view.
fn point_light(center: Vec3, rotation: Quat, range: f32, view_proj: Mat4, segment: &mut impl FnMut(Vec3, Vec3)) {
    geometry::wire_sphere_oriented(center, rotation, range, segment);
    if let Some((right, up)) = geometry::screen_axes(view_proj, center) {
        circle(center, right, up, range, false, segment);
    }
}

/// A spot light's cone out to `range` along its axis: the outer-angle circle
/// there and four side lines to it from the light.
fn spot_cone(frame: Frame, range: f32, outer_angle: f32, segment: &mut impl FnMut(Vec3, Vec3)) {
    let tip = frame.position + frame.forward * range;
    let radius = cone_radius(range, outer_angle);
    circle(tip, frame.right, frame.up, radius, false, segment);
    for side in [frame.right, -frame.right, frame.up, -frame.up] {
        segment(frame.position, tip + side * radius);
    }
}

/// A spot light's inner-angle circle, `range` along its axis, dashed.
fn spot_inner_circle(frame: Frame, range: f32, inner_angle: f32, segment: &mut impl FnMut(Vec3, Vec3)) {
    let tip = frame.position + frame.forward * range;
    circle(
        tip,
        frame.right,
        frame.up,
        cone_radius(range, inner_angle),
        true,
        segment,
    );
}

/// A directional light's disc, facing where it shines, and the parallel
/// rays from its rim the way it shines.
fn directional_light(frame: Frame, segment: &mut impl FnMut(Vec3, Vec3)) {
    circle(
        frame.position,
        frame.right,
        frame.up,
        DIRECTIONAL_DISC_RADIUS,
        false,
        segment,
    );
    for ray in 0..DIRECTIONAL_RAYS {
        let angle = ray as f32 / DIRECTIONAL_RAYS as f32 * TAU;
        let start = frame.position + (frame.right * angle.cos() + frame.up * angle.sin()) * DIRECTIONAL_DISC_RADIUS;
        segment(start, start + frame.forward * DIRECTIONAL_RAY_LENGTH);
    }
}

/// A short line from an area light toward where it shines.
fn area_direction(frame: Frame, segment: &mut impl FnMut(Vec3, Vec3)) {
    segment(frame.position, frame.position + frame.forward * AREA_DIRECTION_LENGTH);
}

/// A circle of `radius` around `center` in the plane of the unit `u` and
/// `v`, starting at `u`; dashed draws every other segment.
fn circle(center: Vec3, u: Vec3, v: Vec3, radius: f32, dashed: bool, segment: &mut impl FnMut(Vec3, Vec3)) {
    let point = |index: usize| {
        let angle = index as f32 / CIRCLE_SEGMENTS as f32 * TAU;
        center + (u * angle.cos() + v * angle.sin()) * radius
    };
    for index in (0..CIRCLE_SEGMENTS).step_by(if dashed { 2 } else { 1 }) {
        segment(point(index), point(index + 1));
    }
}

/// The handles of the light on `entity`, for the view drawing with
/// `view_proj`: a point light's range on the four sides of its circle facing
/// the view, and a spot light's range at its tip and outer angle on its rim.
pub(in crate::world_view) fn handles(world: &World, entity: Entity, view_proj: Mat4) -> Vec<LightHandle> {
    let Some(transform) = world
        .get_component::<WorldTransform3D>(entity)
        .map(|transform| *transform)
    else {
        return Vec::new();
    };
    let frame = Frame::of(&transform);
    if let Some(light) = world.get_component::<PointLight3D>(entity) {
        let Some((right, up)) = geometry::screen_axes(view_proj, frame.position) else {
            return Vec::new();
        };
        let drag = LightDrag::Radius {
            center: frame.position,
            normal: right.cross(up),
        };
        return [right, -right, up, -up]
            .map(|side| LightHandle {
                component: "PointLight3D",
                field: "range",
                value: light.range(),
                min: MIN_RANGE,
                max: f32::MAX,
                at: frame.position + side * light.range(),
                drag,
                write: write_point_range,
            })
            .to_vec();
    }
    if let Some(light) = world.get_component::<SpotLight3D>(entity) {
        let tip = frame.position + frame.forward * light.range();
        return vec![
            LightHandle {
                component: "SpotLight3D",
                field: "range",
                value: light.range(),
                min: MIN_RANGE,
                max: f32::MAX,
                at: tip,
                drag: LightDrag::Reach {
                    origin: frame.position,
                    axis: frame.forward,
                },
                write: write_spot_range,
            },
            LightHandle {
                component: "SpotLight3D",
                field: "outer_angle",
                value: light.outer_angle(),
                min: light.inner_angle().clamp(0.0, MAX_SPOT_ANGLE),
                max: MAX_SPOT_ANGLE,
                at: tip + frame.up * cone_radius(light.range(), light.outer_angle()),
                drag: LightDrag::Angle {
                    origin: frame.position,
                    axis: frame.forward,
                    side: frame.up,
                },
                write: write_spot_outer_angle,
            },
        ];
    }
    Vec::new()
}

// A handle's limits lie within what the setters take, but for one light: a spot
// loaded with an inner angle above `MAX_SPOT_ANGLE` refuses every outer angle
// its handle can reach. A refused write leaves the light as it is, so that
// handle does not move it, and cancelling a drag of a light loaded with a value
// the setter refuses leaves the last value dragged to in the view.

fn write_point_range(world: &mut World, entity: Entity, value: f32) {
    if let Some(mut light) = world.get_component_mut::<PointLight3D>(entity) {
        let _ = light.set_range(value);
    }
}

fn write_spot_range(world: &mut World, entity: Entity, value: f32) {
    if let Some(mut light) = world.get_component_mut::<SpotLight3D>(entity) {
        let _ = light.set_range(value);
    }
}

fn write_spot_outer_angle(world: &mut World, entity: Entity, value: f32) {
    if let Some(mut light) = world.get_component_mut::<SpotLight3D>(entity) {
        let _ = light.set_outer_angle(value);
    }
}

#[cfg(test)]
#[path = "../../tests/world_view/lights.rs"]
mod tests;
