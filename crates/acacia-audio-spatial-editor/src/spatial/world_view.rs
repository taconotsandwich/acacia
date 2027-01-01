//! The World View guide of the selected audio sources, drawn whatever tool is
//! active while the audio gizmos show. A 3D source draws its near and far
//! distances as spheres and, with its cone on, the inner and outer angles as
//! rings around its forward axis with four lines to each; a 2D source draws
//! its distances as circles and its cone as two wedges. The near distance and
//! inner angle take the info color at `NEAR_ALPHA`, the far distance and
//! outer angle at `FAR_ALPHA`.
//!
//! The World View loads only the components its app registers, so the
//! guide's stage registers the source components and their descriptors.

use acacia_app::App;
#[cfg(feature = "dimension-2d")]
use acacia_audio::AudioSource2D;
#[cfg(feature = "dimension-3d")]
use acacia_audio::AudioSource3D;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_audio::AudioSourceComponent as _;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_audio::AudioSourceSettings;
use acacia_core::engine::ToGlam;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_ecs::Active;
#[cfg(feature = "dimension-2d")]
use acacia_ecs::WorldTransform2D;
#[cfg(feature = "dimension-3d")]
use acacia_ecs::WorldTransform3D;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_editor_host::viewport_contract::ViewportViewMode;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_editor_host::world_view::extensions::WorldViewSurface;
use acacia_editor_host::world_view::extensions::{
    WorldViewContext, WorldViewExtension, WorldViewExtensionProvider, WorldViewGuidePainter,
};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_editor_host::world_view::geometry::wire_disc;
#[cfg(feature = "dimension-3d")]
use acacia_editor_host::world_view::geometry::wire_sphere_oriented;
use acacia_editor_host::world_view::stages::{WorldViewAppStage, WorldViewStage};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_editor_protocol::viewport::GizmoKind;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_editor_theme::viewport::{rgba_u8, with_alpha};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_node::NodeComponentRegistry;
#[cfg(feature = "dimension-3d")]
use glam::Quat;
#[cfg(feature = "dimension-2d")]
use glam::Vec2;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use glam::Vec3;

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use super::source::{cone_length, cone_rim};

/// Opacity of the info color on a source's near distance and inner angle.
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub(crate) const NEAR_ALPHA: f32 = 0.9;
/// Opacity of the info color on a source's far distance and outer angle.
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub(crate) const FAR_ALPHA: f32 = 0.45;

/// A source's near and far reach: the distance and, with the cone on, the
/// cone's full angle in degrees.
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn reaches(settings: &AudioSourceSettings) -> [(f32, Option<f32>); 2] {
    [
        (settings.min_distance, settings.cone.map(|cone| cone.inner_angle)),
        (settings.max_distance, settings.cone.map(|cone| cone.outer_angle)),
    ]
}

/// The ranges of a 3D source at `position` turned by `rotation`, each reach
/// in its color of `colors`, near then far.
#[cfg(feature = "dimension-3d")]
fn source_3d(
    settings: &AudioSourceSettings,
    position: Vec3,
    rotation: Quat,
    colors: [[u8; 4]; 2],
    line: &mut impl FnMut(Vec3, Vec3, [u8; 4]),
) {
    let length = cone_length(settings.max_distance);
    let [side, up, forward] = [Vec3::X, Vec3::Y, Vec3::Z].map(|axis| rotation * axis);
    for ((distance, angle), color) in reaches(settings).into_iter().zip(colors) {
        let mut segment = |from, to| line(from, to, color);
        wire_sphere_oriented(position, rotation, distance, &mut segment);
        if let Some(angle) = angle {
            let (center, radius) = cone_rim(position, forward, angle, length);
            wire_disc(center, forward, radius, &mut segment);
            for edge in [side, up, -side, -up] {
                segment(position, center + edge * radius);
            }
        }
    }
}

/// The ranges of a 2D source at `position` turned by `rotation` radians in
/// the XY plane, each reach in its color of `colors`, near then far.
#[cfg(feature = "dimension-2d")]
fn source_2d(
    settings: &AudioSourceSettings,
    position: Vec2,
    rotation: f32,
    colors: [[u8; 4]; 2],
    line: &mut impl FnMut(Vec3, Vec3, [u8; 4]),
) {
    let center = position.extend(0.0);
    let length = cone_length(settings.max_distance);
    let turn = Vec2::from_angle(rotation);
    let side = turn.rotate(Vec2::X).extend(0.0);
    let forward = turn.rotate(Vec2::Y).extend(0.0);
    for ((distance, angle), color) in reaches(settings).into_iter().zip(colors) {
        let mut segment = |from, to| line(from, to, color);
        wire_disc(center, Vec3::Z, distance, &mut segment);
        if let Some(angle) = angle {
            let (tip, span) = cone_rim(center, forward, angle, length);
            for edge in [side, -side] {
                segment(center, tip + edge * span);
            }
        }
    }
}

/// The ranges of every selected source: 3D sources in the 3D view, 2D
/// sources in the 2D view.
struct SourceRanges;

impl WorldViewExtension for SourceRanges {
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    fn draw_guides(&self, context: &WorldViewContext<'_>, painter: &mut dyn WorldViewGuidePainter) {
        if context.info.surface != WorldViewSurface::Editor || !painter.shows(GizmoKind::Audio) {
            return;
        }
        let info = context.info.palette.info;
        let colors = [NEAR_ALPHA, FAR_ALPHA].map(|alpha| rgba_u8(with_alpha(info, alpha)));
        let width = context.info.scale_factor as f32;
        let mut line = |from: Vec3, to: Vec3, color: [u8; 4]| {
            if let (Some(from), Some(to)) = (
                context.projection.screen_point(from),
                context.projection.screen_point(to),
            ) {
                painter.screen_line(from, to, width, color);
            }
        };
        let world = context.world;
        match context.info.view_mode {
            ViewportViewMode::D3 => {
                #[cfg(feature = "dimension-3d")]
                world.for_each_instance::<AudioSource3D>(Active, |entity, source| {
                    if !context.is_selected(entity) {
                        return;
                    }
                    if let Some(transform) = world.get_component::<WorldTransform3D>(entity) {
                        source_3d(
                            source.settings(),
                            transform.position().to_glam(),
                            transform.rotation().to_glam(),
                            colors,
                            &mut line,
                        );
                    }
                });
            }
            ViewportViewMode::D2 => {
                #[cfg(feature = "dimension-2d")]
                world.for_each_instance::<AudioSource2D>(Active, |entity, source| {
                    if !context.is_selected(entity) {
                        return;
                    }
                    if let Some(transform) = world.get_component::<WorldTransform2D>(entity) {
                        source_2d(
                            source.settings(),
                            transform.position().to_glam(),
                            transform.rotation(),
                            colors,
                            &mut line,
                        );
                    }
                });
            }
        }
    }

    #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
    fn draw_guides(&self, _context: &WorldViewContext<'_>, _painter: &mut dyn WorldViewGuidePainter) {}
}

/// Register the source components and their descriptors with the World
/// View's app, so the nodes it loads keep their sources.
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub(crate) fn register_sources(app: &mut App) {
    #[cfg(feature = "dimension-3d")]
    app.world.register_component::<AudioSource3D>("AudioSource3D");
    #[cfg(feature = "dimension-2d")]
    app.world.register_component::<AudioSource2D>("AudioSource2D");
    let mut registry = app.world.resource_mut::<NodeComponentRegistry>();
    #[cfg(feature = "dimension-3d")]
    acacia_audio::register_audio_source_3d_descriptor(&mut registry);
    #[cfg(feature = "dimension-2d")]
    acacia_audio::register_audio_source_2d_descriptor(&mut registry);
}

#[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
pub(crate) fn register_sources(_app: &mut App) {}

const SOURCES_APP: WorldViewAppStage = WorldViewAppStage(WorldViewStage {
    package: "acacia-audio",
    order: 50,
    apply: register_sources,
});

const SOURCE_RANGES: WorldViewExtensionProvider = WorldViewExtensionProvider {
    package: "acacia-audio",
    order: 50,
    create: || Box::new(SourceRanges),
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(SOURCES_APP);
    registry.add(SOURCE_RANGES);
}

#[cfg(all(test, feature = "dimension-2d", feature = "dimension-3d"))]
#[path = "../tests/spatial/world_view.rs"]
mod tests;
