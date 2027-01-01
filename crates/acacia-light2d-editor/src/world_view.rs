//! What 2D lights add to the World View: their components, so the nodes the
//! view loads keep them, a light icon on each, and the guides of their
//! shapes in the 2D view while the lighting gizmos show.
//!
//! A point light draws the circle its radius reaches. A spot light draws
//! its outer cone rays and radius arc along its world rotation (`+X`), plus
//! inner cone rays when `0 < inner_angle < outer_angle`. A directional light
//! has no reach, so it draws three parallel rays the way it shines, a fixed
//! size on screen. An ambient light has no shape; its icon marks it. Guides
//! take the palette's guide color, and the accent for every selected light.

use std::f32::consts::{PI, TAU};

use acacia_app::App;
use acacia_core::engine::ToGlam;
use acacia_ecs::{Active, WorldTransform2D};
use acacia_editor_host::viewport_contract::ViewportViewMode;
use acacia_editor_host::world_view::extensions::{
    WorldViewContext, WorldViewExtension, WorldViewExtensionProvider, WorldViewGuidePainter, WorldViewSurface,
};
use acacia_editor_host::world_view::geometry::{CIRCLE_SEGMENTS, wire_disc};
use acacia_editor_host::world_view::stages::{WorldViewAppStage, WorldViewStage};
use acacia_editor_protocol::viewport::{GizmoIconComponent, GizmoKind};
use acacia_editor_theme::viewport::rgba_u8;
use acacia_light2d::{AmbientLight, DirectionalLight2D, PointLight2D, SpotLight2D};
use acacia_node::{NodeComponent, NodeComponentRegistry};
use glam::{Vec2, Vec3};

/// Length of a directional light's rays, in logical pixels.
pub(crate) const DIRECTIONAL_RAY_PX: f32 = 32.0;
/// Distance between a directional light's neighbouring rays, in logical
/// pixels.
pub(crate) const DIRECTIONAL_RAY_SPACING_PX: f32 = 8.0;

/// The guides of the world's 2D lights.
struct LightShapes2D;

impl WorldViewExtension for LightShapes2D {
    fn draw_guides(&self, context: &WorldViewContext<'_>, painter: &mut dyn WorldViewGuidePainter) {
        if context.info.surface != WorldViewSurface::Editor
            || context.info.view_mode != ViewportViewMode::D2
            || !painter.shows(GizmoKind::Light)
        {
            return;
        }
        let world = context.world;
        let projection = context.projection;
        let scale = context.info.scale_factor as f32;
        let color = |entity| rgba_u8(context.info.palette.guide(context.is_selected(entity)));
        let position = |entity| {
            world
                .get_component::<WorldTransform2D>(entity)
                .map(|transform| transform.position())
        };

        world.for_each_instance::<PointLight2D>(Active, |entity, light| {
            let Some(center) = position(entity) else {
                return;
            };
            let color = color(entity);
            wire_disc(
                center.to_glam().extend(0.0),
                Vec3::Z,
                light.radius(),
                &mut |from, to| {
                    if let (Some(from), Some(to)) = (projection.screen_point(from), projection.screen_point(to)) {
                        painter.screen_line(from, to, scale, color);
                    }
                },
            );
        });

        world.for_each_instance::<SpotLight2D>(Active, |entity, light| {
            let Some(transform) = world.get_component::<WorldTransform2D>(entity) else {
                return;
            };
            let origin = transform.position();
            let rotation = transform.rotation();
            let radius = light.radius();
            let outer = light.outer_angle();
            let inner = light.inner_angle();
            let color = color(entity);
            let mut draw_world = |from: Vec2, to: Vec2| {
                if let (Some(from), Some(to)) = (
                    projection.screen_point(from.extend(0.0)),
                    projection.screen_point(to.extend(0.0)),
                ) {
                    painter.screen_line(from, to, scale, color);
                }
            };

            if outer >= PI - 1e-4 {
                wire_disc(origin.to_glam().extend(0.0), Vec3::Z, radius, &mut |from, to| {
                    if let (Some(from), Some(to)) = (projection.screen_point(from), projection.screen_point(to)) {
                        painter.screen_line(from, to, scale, color);
                    }
                });
                return;
            }

            if outer <= 1e-4 {
                draw_world(origin.to_glam(), origin.to_glam() + Vec2::from_angle(rotation) * radius);
                return;
            }

            draw_world(
                origin.to_glam(),
                origin.to_glam() + Vec2::from_angle(rotation - outer) * radius,
            );
            draw_world(
                origin.to_glam(),
                origin.to_glam() + Vec2::from_angle(rotation + outer) * radius,
            );
            let segments = ((CIRCLE_SEGMENTS as f32 * (2.0 * outer / TAU)).ceil() as usize).max(2);
            let mut previous = origin.to_glam() + Vec2::from_angle(rotation - outer) * radius;
            for step in 1..=segments {
                let t = step as f32 / segments as f32;
                let angle = rotation - outer + 2.0 * outer * t;
                let next = origin.to_glam() + Vec2::from_angle(angle) * radius;
                draw_world(previous, next);
                previous = next;
            }

            if inner > 1e-4 && inner < outer - 1e-4 {
                draw_world(
                    origin.to_glam(),
                    origin.to_glam() + Vec2::from_angle(rotation - inner) * radius,
                );
                draw_world(
                    origin.to_glam(),
                    origin.to_glam() + Vec2::from_angle(rotation + inner) * radius,
                );
            }
        });

        world.for_each_instance::<DirectionalLight2D>(Active, |entity, light| {
            let Some(origin) = position(entity) else {
                return;
            };
            let (Some(start), Some(toward)) = (
                projection.screen_point(origin.to_glam().extend(0.0)),
                projection.screen_point((origin.to_glam() + light.direction().to_glam()).extend(0.0)),
            ) else {
                return;
            };
            let start = Vec2::from_array(start);
            let Some(along) = (Vec2::from_array(toward) - start).try_normalize() else {
                return;
            };
            let color = color(entity);
            let across = along.perp() * DIRECTIONAL_RAY_SPACING_PX * scale;
            for offset in [-1.0, 0.0, 1.0] {
                let from = start + across * offset;
                let to = from + along * DIRECTIONAL_RAY_PX * scale;
                painter.screen_line(from.to_array(), to.to_array(), scale, color);
            }
        });
    }
}

/// Register the 2D light components and their descriptors with the World
/// View's app, so the nodes it loads keep their lights.
pub(crate) fn register_lights(app: &mut App) {
    app.world.register_component::<PointLight2D>("PointLight2D");
    app.world.register_component::<SpotLight2D>("SpotLight2D");
    app.world.register_component::<DirectionalLight2D>("DirectionalLight2D");
    app.world.register_component::<AmbientLight>("AmbientLight");
    let mut registry = app.world.resource_mut::<NodeComponentRegistry>();
    acacia_light2d::register_point_light_2d_descriptor(&mut registry);
    acacia_light2d::register_spot_light_2d_descriptor(&mut registry);
    acacia_light2d::register_directional_light_2d_descriptor(&mut registry);
    acacia_light2d::register_ambient_light_descriptor(&mut registry);
}

const LIGHTS_APP: WorldViewAppStage = WorldViewAppStage(WorldViewStage {
    package: "acacia-lighting2d",
    order: 36,
    apply: register_lights,
});

const LIGHT_SHAPES: WorldViewExtensionProvider = WorldViewExtensionProvider {
    package: "acacia-lighting2d",
    order: 36,
    create: || Box::new(LightShapes2D),
};

/// The scene view marks every 2D light with the light icon, so a light with
/// nothing else to see can be seen and clicked.
const LIGHT_ICONS: [GizmoIconComponent; 4] = [
    GizmoIconComponent {
        component: <PointLight2D as NodeComponent>::DESCRIPTOR_KEY,
        kind: GizmoKind::Light,
    },
    GizmoIconComponent {
        component: <SpotLight2D as NodeComponent>::DESCRIPTOR_KEY,
        kind: GizmoKind::Light,
    },
    GizmoIconComponent {
        component: <DirectionalLight2D as NodeComponent>::DESCRIPTOR_KEY,
        kind: GizmoKind::Light,
    },
    GizmoIconComponent {
        component: <AmbientLight as NodeComponent>::DESCRIPTOR_KEY,
        kind: GizmoKind::Light,
    },
];

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(LIGHTS_APP);
    registry.add(LIGHT_SHAPES);
    for icon in LIGHT_ICONS {
        registry.add(icon);
    }
}

#[cfg(test)]
#[path = "tests/world_view.rs"]
mod tests;
