//! The screen-space icons of the nodes the packages mark: lights, cameras
//! and audio sources, which may have nothing else to see or click.

use std::f32::consts::{FRAC_PI_4, TAU};

use acacia_core::Entity;
use acacia_editor_protocol::viewport::{GizmoIconComponent, GizmoKind};
use acacia_editor_theme::viewport::rgba_u8;
use acacia_gizmos::{GizmoConfigStore, GizmoGroup};
use acacia_node::NodeComponentRegistry;
use glam::{Vec2, Vec3};

use super::ViewportRenderer;
use super::drawing::{OverlayMarks, project_world_point_exact, world_point_to_screen_2d};

/// The side of the square a node's icon fills on screen, in logical pixels.
pub(super) const ICON_PX: f32 = 24.0;
/// The segments of a full circle in an icon.
const ICON_CIRCLE_SEGMENTS: usize = 16;

/// A node's icon on screen: the kind it stands for and its centre, in
/// buffer pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ScreenIcon {
    pub(super) entity: Entity,
    pub(super) kind: GizmoKind,
    pub(super) centre: Vec2,
}

/// The gizmo group whose visibility shows or hides `kind`.
fn group(kind: GizmoKind) -> GizmoGroup {
    match kind {
        GizmoKind::Light => GizmoGroup::LIGHTING,
        GizmoKind::Camera => GizmoGroup::CAMERAS,
        GizmoKind::Audio => GizmoGroup::AUDIO,
    }
}

impl ViewportRenderer {
    /// Whether the gizmos of `kind` show: gizmos are on and the kind's group
    /// is. A world without gizmo settings shows every kind.
    pub(super) fn shows_gizmo(&self, kind: GizmoKind) -> bool {
        self.app
            .world
            .get_resource::<GizmoConfigStore>()
            .is_none_or(|store| store.is_enabled() && store.group(group(kind)).enabled)
    }

    /// Half the side of an icon's square, in buffer pixels.
    pub(super) fn icon_half_px(&self) -> f32 {
        ICON_PX * 0.5 * self.scale_factor as f32
    }

    /// The icons of the loaded nodes, in entity order: each active node that
    /// holds a component the packages mark, of a kind that shows, and sits
    /// in front of the view.
    pub(super) fn screen_icons(&self) -> Vec<ScreenIcon> {
        let world = &self.app.world;
        let Some(registry) = world.get_resource::<NodeComponentRegistry>() else {
            return Vec::new();
        };
        let marked: Vec<_> = acacia_editor_protocol::editor_registry()
            .entries::<GizmoIconComponent>()
            .iter()
            .filter(|icon| self.shows_gizmo(icon.kind))
            .filter_map(|icon| {
                let descriptor = registry
                    .descriptors()
                    .find(|descriptor| descriptor.component_descriptor.key.as_str() == icon.component)?;
                Some((descriptor.type_id, icon.kind))
            })
            .collect();
        if marked.is_empty() {
            return Vec::new();
        }
        let mut entities: Vec<Entity> = self.entity_to_node.keys().copied().collect();
        entities.sort_unstable();
        entities
            .into_iter()
            .filter(|&entity| world.is_active_in_hierarchy(entity))
            .filter_map(|entity| {
                let kind = marked
                    .iter()
                    .find(|(type_id, _)| world.has_component_by_id(entity, *type_id))?
                    .1;
                let position = self.world_pose_of(entity)?.position;
                Some(ScreenIcon {
                    entity,
                    kind,
                    centre: self.screen_position(position)?,
                })
            })
            .collect()
    }

    /// Where the world point `position` lands in the view, in buffer pixels:
    /// through the 2D view's rect, else the 3D view's projection.
    pub(super) fn screen_position(&self, position: Vec3) -> Option<Vec2> {
        if let Some(rect) = self.editor_2d_view_rect() {
            let (x, y) = world_point_to_screen_2d(rect, position.truncate(), self.width, self.height)?;
            return Some(Vec2::new(x as f32, y as f32));
        }
        project_world_point_exact(
            position,
            self.editor_view_projection_3d(),
            self.width.max(1) as f32,
            self.height.max(1) as f32,
        )
        .map(Vec2::from_array)
    }

    /// The icon under buffer pixel `(x, y)`: of those whose square holds the
    /// point, the one centred nearest it.
    pub(super) fn icon_at(&self, x: f32, y: f32) -> Option<ScreenIcon> {
        let point = Vec2::new(x, y);
        let half = self.icon_half_px();
        self.screen_icons()
            .into_iter()
            .filter(|icon| {
                let offset = (icon.centre - point).abs();
                offset.x <= half && offset.y <= half
            })
            .min_by(|a, b| a.centre.distance(point).total_cmp(&b.centre.distance(point)))
    }

    /// Draw each node's icon as lines: `--text-2`, `--text` under the
    /// pointer, the accent when the node is selected.
    pub(super) fn draw_gizmo_icons(&self, marks: &mut OverlayMarks) {
        let palette = self.palette();
        let hovered = self.hover_point.and_then(|(x, y)| self.icon_at(x, y));
        let half = self.icon_half_px();
        for icon in self.screen_icons() {
            let selected = self
                .entity_to_node
                .get(&icon.entity)
                .is_some_and(|node| self.selection.contains(node));
            let color = if selected {
                palette.accent
            } else if hovered.is_some_and(|hovered| hovered.entity == icon.entity) {
                palette.text
            } else {
                palette.text_2
            };
            let color = rgba_u8(color);
            for stroke in glyph(icon.kind) {
                let point = |unit: Vec2| {
                    let at = icon.centre + unit * half;
                    (at.x.round() as i32, at.y.round() as i32)
                };
                for pair in stroke.windows(2) {
                    marks.line(point(pair[0]), point(pair[1]), color);
                }
            }
        }
    }
}

/// The strokes of the icon of `kind`, each a run of points in a square from
/// -1 to 1, y down: a bulb, a camera body with its lens, or a speaker with
/// two arcs of sound.
fn glyph(kind: GizmoKind) -> Vec<Vec<Vec2>> {
    let v = Vec2::new;
    match kind {
        GizmoKind::Light => vec![
            // The globe, open below where the neck meets it, 60 degrees
            // either side of straight down.
            arc(v(0.0, -0.3), 0.5, TAU / 3.0, TAU + TAU / 6.0),
            vec![v(-0.25, 0.133), v(-0.25, 0.5), v(0.25, 0.5), v(0.25, 0.133)],
            vec![v(-0.2, 0.75), v(0.2, 0.75)],
        ],
        GizmoKind::Camera => vec![
            vec![
                v(-0.85, -0.45),
                v(0.85, -0.45),
                v(0.85, 0.6),
                v(-0.85, 0.6),
                v(-0.85, -0.45),
            ],
            vec![v(-0.3, -0.45), v(-0.15, -0.7), v(0.15, -0.7), v(0.3, -0.45)],
            arc(v(0.0, 0.08), 0.32, 0.0, TAU),
        ],
        GizmoKind::Audio => vec![
            vec![
                v(-0.85, -0.25),
                v(-0.45, -0.25),
                v(-0.05, -0.65),
                v(-0.05, 0.65),
                v(-0.45, 0.25),
                v(-0.85, 0.25),
                v(-0.85, -0.25),
            ],
            arc(v(-0.05, 0.0), 0.4, -FRAC_PI_4, FRAC_PI_4),
            arc(v(-0.05, 0.0), 0.75, -FRAC_PI_4, FRAC_PI_4),
        ],
    }
}

/// Points along the circle of `radius` around `centre` from angle `from` to
/// `to`, in radians, y down.
fn arc(centre: Vec2, radius: f32, from: f32, to: f32) -> Vec<Vec2> {
    let steps = ((to - from).abs() / TAU * ICON_CIRCLE_SEGMENTS as f32).ceil().max(1.0) as usize;
    (0..=steps)
        .map(|step| {
            let angle = from + (to - from) * step as f32 / steps as f32;
            centre + Vec2::new(angle.cos(), angle.sin()) * radius
        })
        .collect()
}
