use acacia_core::engine::ToScript;
use std::f32::consts::TAU;

use acacia_core::{AssetId, Color, NodePose3D, Vector3};
use acacia_editor_host::world_view::{ToolHandleOverlayVisual, geometry::tool_shape_wireframe, view3d::WorldView3d};
use acacia_editor_protocol::viewport::{
    GizmoDepthMode, GizmoMarkerShape as ProtocolMarkerShape, ToolHandle, ToolHandleKind, ToolShape, ToolView,
};
use acacia_gizmos::handles::{
    HandleVisual, draw_axis_slider, draw_bounds_2d, draw_bounds_3d, draw_button_2d, draw_button_3d, draw_free_move_2d,
    draw_free_move_3d, draw_position_handle, draw_radius_2d, draw_radius_3d, draw_rotation_disc, draw_rotation_handle,
    draw_scale_handle,
};
use acacia_gizmos::{
    GizmoDepthMode as DrawnDepthMode, GizmoGroup, GizmoMarkerShape, Gizmos2D, Gizmos3D, TransformGizmoPart,
};
use glam::{Mat4, Quat, Vec2, Vec3};

use super::assets::read_imported_output;
use super::drawing::OverlayMarks;
use super::gizmo::transform_gizmo_palette;
use super::{ViewportRenderer, WorldViewImportStore};

/// The segments a screen disc is filled with.
const DISC_SEGMENTS: usize = 24;

/// How much of an occluded shape shows behind the world, as the engine's gizmo
/// styles start with.
const OCCLUDED_ALPHA: f32 = 0.25;

/// The triangles of an imported mesh a tool draws.
pub(super) struct ToolMesh {
    positions: Vec<Vec3>,
    indices: Vec<u32>,
}

impl ViewportRenderer {
    /// The world ray (origin, normalized direction) through render-buffer
    /// pixel `(x, y)`, from the camera the view draws its 3D world from.
    pub fn ray_at(&self, x: f32, y: f32) -> ([f32; 3], [f32; 3]) {
        let (origin, direction) = self.camera_ray(x, y);
        (origin.to_array(), direction.to_array())
    }

    /// The render-buffer pixel a world point draws at, while it is in view.
    pub fn screen_point(&self, world: [f32; 3]) -> Option<[i32; 2]> {
        let point = self.gizmo_camera_view().world_to_screen(Vec3::from_array(world))?;
        Some([point.x.round() as i32, point.y.round() as i32])
    }

    /// Replace the shapes the active editor tool draws in the view.
    pub fn set_tool_shapes(&mut self, shapes: Vec<ToolShape>) {
        self.tool_shapes = shapes;
    }

    /// Replace the declarative handles and hover/active visual state for the active tool.
    pub fn set_tool_handles(&mut self, handles: Vec<ToolHandle>, visual: ToolHandleOverlayVisual) {
        self.tool_handles = handles;
        self.tool_handle_visual = visual;
    }

    /// The view the active editor tool draws for: the scene view's world
    /// view-projection and its size in logical pixels.
    pub fn tool_view(&self) -> ToolView {
        let scale = self.scale_factor.max(f64::EPSILON);
        ToolView {
            view_projection: self.gizmo_camera_view().view_proj.to_cols_array(),
            size: [
                (f64::from(self.width) / scale) as f32,
                (f64::from(self.height) / scale) as f32,
            ],
        }
    }

    /// Paint the tool's overlay shapes, in the order it drew them.
    pub(super) fn draw_tool_shapes(&self, marks: &mut OverlayMarks) {
        if self.tool_shapes.is_empty() {
            return;
        }
        let camera = self.gizmo_camera_view();
        let screen = |point: [f32; 3]| camera.world_to_screen(point.into()).map(|p| p.to_array());
        let scale = self.scale_factor as f32;
        for shape in &self.tool_shapes {
            match *shape {
                ToolShape::Line {
                    from,
                    to,
                    color,
                    depth_mode: GizmoDepthMode::Overlay,
                } => line(marks, screen(from), screen(to), color),
                ToolShape::Triangle {
                    a,
                    b,
                    c,
                    color,
                    depth_mode: GizmoDepthMode::Overlay,
                } => {
                    if let (Some(a), Some(b), Some(c)) = (screen(a), screen(b), screen(c)) {
                        marks.triangle([a, b, c], rgba(color));
                    }
                }
                ToolShape::WireBox {
                    center: _,
                    rotation: _,
                    size: _,
                    color,
                    depth_mode: GizmoDepthMode::Overlay,
                }
                | ToolShape::WireSphere {
                    center: _,
                    rotation: _,
                    radius: _,
                    color,
                    depth_mode: GizmoDepthMode::Overlay,
                }
                | ToolShape::WireDisc {
                    center: _,
                    normal: _,
                    radius: _,
                    color,
                    depth_mode: GizmoDepthMode::Overlay,
                } => tool_shape_wireframe(shape, &mut |from, to| {
                    line(marks, screen(from.to_array()), screen(to.to_array()), color);
                }),
                ToolShape::ScreenSquare { at, pixels, color } => {
                    if let Some([x, y]) = screen(at) {
                        let half = pixels * scale * 0.5;
                        let corners = [
                            [x - half, y - half],
                            [x + half, y - half],
                            [x + half, y + half],
                            [x - half, y + half],
                        ];
                        marks.triangle([corners[0], corners[1], corners[2]], rgba(color));
                        marks.triangle([corners[0], corners[2], corners[3]], rgba(color));
                    }
                }
                ToolShape::ScreenDisc { at, pixels, color } => {
                    if let Some(centre) = screen(at) {
                        let radius = pixels * scale * 0.5;
                        let half = DISC_SEGMENTS / 2;
                        let offset = |index: usize| {
                            let angle = index as f32 / DISC_SEGMENTS as f32 * TAU;
                            [radius * angle.cos(), radius * angle.sin()]
                        };
                        for index in 0..half {
                            let a = offset(index);
                            let b = offset(index + 1);
                            marks.triangle(
                                [
                                    centre,
                                    [centre[0] + a[0], centre[1] + a[1]],
                                    [centre[0] + b[0], centre[1] + b[1]],
                                ],
                                rgba(color),
                            );
                            marks.triangle(
                                [
                                    centre,
                                    [centre[0] - a[0], centre[1] - a[1]],
                                    [centre[0] - b[0], centre[1] - b[1]],
                                ],
                                rgba(color),
                            );
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// Queue the tool's other shapes and its meshes for the editor frame
    /// about to render: hidden by the 3D view's world, or on top in the 2D view.
    /// Immediate draws clear after each frame.
    pub(super) fn queue_tool_shapes(&mut self) {
        let in_2d = self.editor_2d_view_rect().is_some();
        let Self {
            app,
            tool_shapes,
            tool_meshes,
            import_store,
            view_3d,
            ..
        } = self;
        if tool_shapes.is_empty() {
            return;
        }
        let Some(mut gizmos) = app.world.get_resource_mut::<Gizmos3D>() else {
            return;
        };
        let mut scoped = gizmos.with_group(GizmoGroup::EDITOR_HANDLES);
        for shape in tool_shapes.iter() {
            let depth_mode = match shape.depth_mode() {
                Some(GizmoDepthMode::Overlay) => continue,
                _ if in_2d => DrawnDepthMode::Overlay,
                Some(GizmoDepthMode::Occluded) => DrawnDepthMode::Occluded(OCCLUDED_ALPHA),
                Some(GizmoDepthMode::DepthTested) | None => DrawnDepthMode::DepthTested,
            };
            let mut scoped = scoped.with_depth_mode(depth_mode);
            match *shape {
                ToolShape::Line { from, to, color, .. } => {
                    scoped.line(Vector3::from_array(from), Vector3::from_array(to), color_of(color))
                }
                ToolShape::Triangle { a, b, c, color, .. } => scoped.triangle(
                    Vector3::from_array(a),
                    Vector3::from_array(b),
                    Vector3::from_array(c),
                    color_of(color),
                ),
                ToolShape::WireBox {
                    rotation,
                    center,
                    size,
                    color,
                    ..
                } => scoped.wire_box(
                    NodePose3D::new(
                        Vector3::from_array(center),
                        rotation_or_identity(rotation).to_script(),
                        Vector3::ONE,
                    ),
                    Vector3::from_array(size),
                    color_of(color),
                ),
                ToolShape::WireSphere {
                    center,
                    rotation: None,
                    radius,
                    color,
                    ..
                } => scoped.wire_sphere(Vector3::from_array(center), radius, color_of(color)),
                ToolShape::WireSphere {
                    center,
                    rotation: Some(rotation),
                    radius,
                    color,
                    ..
                } => {
                    let mut posed = scoped.with_pose(NodePose3D::new(
                        Vector3::from_array(center),
                        rotation_or_identity(Some(rotation)).to_script(),
                        Vector3::ONE,
                    ));
                    posed.wire_sphere(Vector3::ZERO, radius, color_of(color));
                }
                ToolShape::WireDisc {
                    center,
                    normal,
                    radius,
                    color,
                    ..
                } => scoped.circle(
                    Vector3::from_array(center),
                    Vector3::from_array(normal),
                    radius,
                    color_of(color),
                ),
                ToolShape::Mesh { ref mesh, world, tint } => {
                    let Ok(mesh) = mesh.parse::<AssetId>() else {
                        continue;
                    };
                    let cached = tool_meshes
                        .entry(mesh)
                        .or_insert_with(|| read_tool_mesh(view_3d.as_deref(), import_store.as_ref(), mesh));
                    let Some(mesh) = cached else {
                        continue;
                    };
                    let world = Mat4::from_cols_array(&world);
                    let tint = color_of(tint);
                    let corner = |index: u32| {
                        let position = mesh.positions.get(index as usize)?;
                        Some(world.transform_point3(*position))
                    };
                    for &[a, b, c] in mesh.indices.as_chunks::<3>().0 {
                        if let (Some(a), Some(b), Some(c)) = (corner(a), corner(b), corner(c)) {
                            scoped.triangle(a.to_script(), b.to_script(), c.to_script(), tint);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// Queue the active tool's declarative handles into [`Gizmos2D`] (2D view)
    /// or [`Gizmos3D`] (3D view) using the editor viewport theme palette.
    pub(super) fn queue_tool_handles(&mut self) {
        if self.tool_handles.is_empty() {
            return;
        }
        let is_2d_view = self.editor_2d_view_rect().is_some() || self.editor_2d_view_requested();
        let camera = self.gizmo_camera_view();
        let palette = transform_gizmo_palette(&self.palette());
        let overlay = self.tool_handle_visual;
        let handles = self.tool_handles.clone();
        if is_2d_view {
            let Some(mut gizmos) = self.app.world.get_resource_mut::<Gizmos2D>() else {
                return;
            };
            for handle in &handles {
                if !handle.is_2d() {
                    continue;
                }
                let visual = handle_visual_for(handle.id, overlay);
                match handle.spec {
                    ToolHandleKind::FreeMove2D {
                        position,
                        size_px,
                        shape,
                        color,
                    } => draw_free_move_2d(
                        &mut gizmos,
                        Vec2::from_array(position),
                        size_px,
                        marker_shape(shape),
                        color.map(color_of),
                        &camera,
                        &palette,
                        visual,
                    ),
                    ToolHandleKind::Radius2D { center, radius, color } => draw_radius_2d(
                        &mut gizmos,
                        Vec2::from_array(center),
                        radius,
                        color.map(color_of),
                        &camera,
                        &palette,
                        visual,
                    ),
                    ToolHandleKind::Bounds2D { min, max, color } => draw_bounds_2d(
                        &mut gizmos,
                        acacia_core::engine::rect_between(Vec2::from_array(min), Vec2::from_array(max)),
                        color.map(color_of),
                        &camera,
                        &palette,
                        visual,
                    ),
                    ToolHandleKind::Button2D {
                        position,
                        size_px,
                        shape,
                        color,
                    } => draw_button_2d(
                        &mut gizmos,
                        Vec2::from_array(position),
                        size_px,
                        marker_shape(shape),
                        color.map(color_of),
                        &camera,
                        &palette,
                        visual,
                    ),
                    _ => {}
                }
            }
        } else {
            let Some(mut gizmos) = self.app.world.get_resource_mut::<Gizmos3D>() else {
                return;
            };
            for handle in &handles {
                if handle.is_2d() {
                    continue;
                }
                let visual = handle_visual_for(handle.id, overlay);
                match handle.spec {
                    ToolHandleKind::Position { position, rotation } => draw_position_handle(
                        &mut gizmos,
                        Vec3::from_array(position),
                        Quat::from_array(rotation),
                        &camera,
                        &palette,
                        visual,
                    ),
                    ToolHandleKind::Rotation { position, rotation } => draw_rotation_handle(
                        &mut gizmos,
                        Vec3::from_array(position),
                        Quat::from_array(rotation),
                        &camera,
                        &palette,
                        visual,
                    ),
                    ToolHandleKind::Scale {
                        position,
                        rotation,
                        scale,
                    } => draw_scale_handle(
                        &mut gizmos,
                        Vec3::from_array(position),
                        Quat::from_array(rotation),
                        Vec3::from_array(scale),
                        &camera,
                        &palette,
                        visual,
                    ),
                    ToolHandleKind::AxisSlider {
                        position,
                        direction,
                        color,
                    } => draw_axis_slider(
                        &mut gizmos,
                        Vec3::from_array(position),
                        Vec3::from_array(direction),
                        color.map(color_of),
                        &camera,
                        &palette,
                        visual,
                    ),
                    ToolHandleKind::FreeMove3D {
                        position,
                        size_px,
                        shape,
                        color,
                    } => draw_free_move_3d(
                        &mut gizmos,
                        Vec3::from_array(position),
                        size_px,
                        marker_shape(shape),
                        color.map(color_of),
                        &camera,
                        &palette,
                        visual,
                    ),
                    ToolHandleKind::Radius3D {
                        center,
                        radius,
                        axis,
                        color,
                    } => draw_radius_3d(
                        &mut gizmos,
                        Vec3::from_array(center),
                        radius,
                        Vec3::from_array(axis),
                        color.map(color_of),
                        &camera,
                        &palette,
                        visual,
                    ),
                    ToolHandleKind::RotationDisc {
                        center, axis, color, ..
                    } => draw_rotation_disc(
                        &mut gizmos,
                        Vec3::from_array(center),
                        Vec3::from_array(axis),
                        color.map(color_of),
                        &camera,
                        &palette,
                        visual,
                    ),
                    ToolHandleKind::Bounds3D { min, max, color } => draw_bounds_3d(
                        &mut gizmos,
                        acacia_core::engine::aabb3d(Vec3::from_array(min), Vec3::from_array(max)),
                        color.map(color_of),
                        &camera,
                        &palette,
                        visual,
                    ),
                    ToolHandleKind::Button3D {
                        position,
                        size_px,
                        shape,
                        color,
                    } => draw_button_3d(
                        &mut gizmos,
                        Vec3::from_array(position),
                        size_px,
                        marker_shape(shape),
                        color.map(color_of),
                        &camera,
                        &palette,
                        visual,
                    ),
                    _ => {}
                }
            }
        }
    }

    /// Forget the meshes tools drew that `changed` replaced or `removed`
    /// took away.
    pub(super) fn forget_tool_meshes(&mut self, changed: &[AssetId], removed: &[AssetId]) {
        for id in changed.iter().chain(removed) {
            self.tool_meshes.remove(id);
        }
    }
}

fn read_tool_mesh(
    view: Option<&dyn WorldView3d>,
    store: Option<&WorldViewImportStore>,
    id: AssetId,
) -> Option<ToolMesh> {
    let store = store?;
    let bytes = read_imported_output(store, id).ok()??;
    let (positions, indices) = view?
        .decode_mesh(&bytes, id)
        .inspect_err(|error| store.report_undecodable(id, error.to_string()))
        .ok()?;
    Some(ToolMesh { positions, indices })
}

fn line(marks: &mut OverlayMarks, from: Option<[f32; 2]>, to: Option<[f32; 2]>, color: [f32; 4]) {
    if let (Some(from), Some(to)) = (from, to) {
        let pixel = |point: [f32; 2]| (point[0].round() as i32, point[1].round() as i32);
        marks.line(pixel(from), pixel(to), rgba(color));
    }
}

fn color_of(rgba: [f32; 4]) -> Color {
    acacia_core::engine::color(rgba[0], rgba[1], rgba[2], rgba[3])
}

fn rotation_or_identity(rotation: Option<[f32; 4]>) -> glam::Quat {
    rotation
        .map(glam::Quat::from_array)
        .filter(|q| q.is_finite() && q.length_squared() > 0.0)
        .map_or(glam::Quat::IDENTITY, glam::Quat::normalize)
}

fn rgba(color: [f32; 4]) -> [u8; 4] {
    color.map(|channel| (channel.clamp(0.0, 1.0) * 255.0).round() as u8)
}

fn handle_visual_for(id: u64, overlay: ToolHandleOverlayVisual) -> HandleVisual {
    let hovered = overlay.hovered == Some(id);
    let active = overlay.active == Some(id);
    HandleVisual {
        hovered,
        active,
        hovered_part: if hovered {
            overlay.hovered_part
        } else {
            TransformGizmoPart::None
        },
        active_part: if active {
            overlay.active_part
        } else {
            TransformGizmoPart::None
        },
        hovered_face: if hovered { overlay.hovered_face } else { None },
        active_face: if active { overlay.active_face } else { None },
        drag_start_pose: if active { overlay.drag_start_pose } else { None },
        drag_delta_angle: if active { overlay.drag_delta_angle } else { 0.0 },
    }
}

fn marker_shape(shape: ProtocolMarkerShape) -> GizmoMarkerShape {
    match shape {
        ProtocolMarkerShape::Dot => GizmoMarkerShape::Dot,
        ProtocolMarkerShape::Ring => GizmoMarkerShape::Ring,
        ProtocolMarkerShape::Diamond => GizmoMarkerShape::Diamond,
        ProtocolMarkerShape::Cross => GizmoMarkerShape::Cross,
        ProtocolMarkerShape::Square => GizmoMarkerShape::Square,
        ProtocolMarkerShape::SquareOutline => GizmoMarkerShape::SquareOutline,
    }
}
