use acacia_gizmos::{
    gizmo_hit_test, gizmo_screen_scale, project_mouse_onto_axis, project_mouse_onto_plane,
    GizmoAxis, GizmoTool,
};
use acacia_loader::Handle;
use acacia_material::{MaterialStore, UnlitMaterial};
use acacia_mesh::{cube_mesh, Mesh};
use acacia_render::camera::{Camera3D, Projection};
use acacia_render::components::{MaterialId, MeshFilter, MeshRenderer};
use glam::{Quat, Vec3};

#[cfg(feature = "editor-package-acacia-render2d")]
use super::drawing::{draw_cross, draw_line, world_point_to_screen_2d};
use super::ViewportRenderer;
use acacia_ecs::GlobalTransform3D;

const GIZMO_AXIS_COLORS: [[f32; 4]; 3] = [
    [0.90, 0.22, 0.20, 1.0],
    [0.30, 0.85, 0.28, 1.0],
    [0.28, 0.48, 0.95, 1.0],
];

#[cfg(feature = "editor-package-acacia-render2d")]
pub(super) const EDITOR_GIZMO_2D_X: [u8; 4] = [245, 74, 70, 255];
#[cfg(feature = "editor-package-acacia-render2d")]
pub(super) const EDITOR_GIZMO_2D_Y: [u8; 4] = [70, 225, 96, 255];
#[cfg(feature = "editor-package-acacia-render2d")]
const EDITOR_GIZMO_2D_ORIGIN: [u8; 4] = [255, 232, 96, 255];
#[cfg(feature = "editor-package-acacia-render2d")]
const EDITOR_GIZMO_2D_LENGTH_PX: f32 = 58.0;
#[cfg(feature = "editor-package-acacia-render2d")]
const EDITOR_GIZMO_2D_TIP_PX: f32 = 6.0;

/// Thin axis-box half-thickness as a fraction of the on-screen gizmo length.
const GIZMO_THICKNESS: f32 = 0.06;

/// A node's local transform — the triple `EditorService::set_node_transform`
/// consumes. A gizmo drag produces a fresh one of these each mouse move.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TransformValues {
    pub position: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
}

/// An in-progress gizmo drag. Everything needed to turn an absolute mouse
/// position into a new transform is captured on mouse-down, so each move
/// computes an absolute delta from the start and never accumulates drift.
pub(super) struct GizmoDrag {
    tool: GizmoTool,
    axis: GizmoAxis,
    axis_dir: Vec3,
    /// World-space gizmo origin (the selected node's world position) at start.
    origin: Vec3,
    /// Mouse projection onto the drag axis at start (translate/scale).
    start_axis_point: Vec3,
    /// In-plane mouse angle at start (rotate).
    start_angle: f32,
    /// The selected node's local transform at start.
    start: TransformValues,
    /// On-screen gizmo length at start (scale-tool sensitivity reference).
    gizmo_scale: f32,
}

pub(super) fn spawn_gizmo_entities(
    app: &mut acacia_app::App,
) -> ([acacia_core::Entity; 3], [acacia_core::Entity; 3]) {
    let mesh = Handle::<Mesh>::new(acacia_core::AssetId::new());
    mesh.set_loading();
    mesh.set_loaded(cube_mesh());

    let axes = std::array::from_fn(|i| spawn_gizmo_entity(app, mesh.clone(), GIZMO_AXIS_COLORS[i]));
    let tips = std::array::from_fn(|i| spawn_gizmo_entity(app, mesh.clone(), GIZMO_AXIS_COLORS[i]));
    (axes, tips)
}

fn spawn_gizmo_entity(
    app: &mut acacia_app::App,
    mesh: Handle<Mesh>,
    base_color: [f32; 4],
) -> acacia_core::Entity {
    let entity = app.world.spawn();
    let material = MaterialId(acacia_core::AssetId::new());
    if let Some(store) = app.world.get_resource_mut::<MaterialStore>() {
        store.insert(
            material,
            UnlitMaterial {
                base_color,
                ..Default::default()
            },
        );
    }
    app.world.add_component(
        entity,
        MeshFilter {
            mesh,
            lod_meshes: Vec::new(),
        },
    );
    app.world.add_component(
        entity,
        MeshRenderer {
            material,
            enabled: false,
            ..Default::default()
        },
    );
    app.world.add_component(
        entity,
        GlobalTransform3D {
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    entity
}

/// Unit world-space direction for a gizmo axis (`None` collapses to zero).
fn axis_unit(axis: GizmoAxis) -> Vec3 {
    match axis {
        GizmoAxis::X => Vec3::X,
        GizmoAxis::Y => Vec3::Y,
        GizmoAxis::Z => Vec3::Z,
        GizmoAxis::None => Vec3::ZERO,
    }
}

/// Signed angle of `v` within the plane whose normal is `axis`, measured from an
/// arbitrary but stable in-plane reference. Used to turn a rotate-drag into a
/// delta angle about `axis`.
fn angle_in_plane(v: Vec3, axis: Vec3) -> f32 {
    // Build a stable basis (u, w) spanning the plane normal to `axis`.
    let reference = if axis.x.abs() < 0.9 { Vec3::X } else { Vec3::Y };
    let u = (reference - axis * reference.dot(axis)).normalize_or_zero();
    let w = axis.cross(u);
    v.dot(w).atan2(v.dot(u))
}

impl ViewportRenderer {
    /// Set the active manipulation tool (translate / rotate / scale).
    pub fn set_gizmo_tool(&mut self, tool: GizmoTool) {
        self.gizmo_tool = tool;
    }

    /// Show or hide the transform gizmo. Hidden in the Select tool so clicks only
    /// pick; shown for Move/Rotate/Scale. Cancels any in-flight drag when hiding.
    pub fn set_gizmo_visible(&mut self, visible: bool) {
        self.gizmo_visible = visible;
        if !visible {
            self.gizmo_drag = None;
        }
    }

    /// Camera parameters in the form the gizmo math wants: eye, look-at target,
    /// and vertical FOV — the same no-roll view the renderer draws with.
    fn gizmo_camera(&self) -> ([f64; 3], [f64; 3], f64) {
        let eye = self.editor_camera.eye();
        let target = self.editor_camera.target();
        let fov = match self.app.world.get_component::<Camera3D>(self.camera) {
            Some(camera) => match camera.projection {
                Projection::Perspective { fov_y, .. } => fov_y as f64,
                _ => std::f64::consts::FRAC_PI_4,
            },
            None => std::f64::consts::FRAC_PI_4,
        };
        (
            [eye.x as f64, eye.y as f64, eye.z as f64],
            [target.x as f64, target.y as f64, target.z as f64],
            fov,
        )
    }

    /// Hit-test the gizmo axis handles at viewport pixel `(x, y)`. Always tests
    /// the straight axis handles (matching the rendered boxes) regardless of the
    /// active tool, so grab zones line up with what is drawn. `GizmoAxis::None`
    /// when no handle is near or nothing is selected.
    pub fn gizmo_axis_at(&self, x: f64, y: f64) -> GizmoAxis {
        if !self.gizmo_visible {
            return GizmoAxis::None;
        }
        let Some(origin) = self.selected_world_position() else {
            return GizmoAxis::None;
        };
        let (eye, target, fov) = self.gizmo_camera();
        gizmo_hit_test(
            origin,
            eye,
            target,
            fov,
            x,
            y,
            self.width,
            self.height,
            GizmoTool::Move,
        )
    }

    /// Hit-test the gizmo at `(x, y)` and, if an axis handle is grabbed, begin a
    /// drag from `start`. Returns true if a drag started — the caller then treats
    /// the gesture as a gizmo drag rather than a camera move or a click-select.
    pub fn try_begin_gizmo_drag(&mut self, x: f64, y: f64, start: TransformValues) -> bool {
        let axis = self.gizmo_axis_at(x, y);
        self.begin_gizmo_drag(axis, x, y, start)
    }

    /// Begin a gizmo drag on `axis`, capturing the start state from the selected
    /// node's local transform `start`. Returns false (no drag) if nothing is
    /// selected or the axis is None.
    pub fn begin_gizmo_drag(
        &mut self,
        axis: GizmoAxis,
        x: f64,
        y: f64,
        start: TransformValues,
    ) -> bool {
        if axis == GizmoAxis::None {
            return false;
        }
        let Some(origin) = self.selected_world_position() else {
            return false;
        };
        let (eye, target, fov) = self.gizmo_camera();
        let axis_dir = axis_unit(axis);
        let start_axis_point = project_mouse_onto_axis(
            x,
            y,
            self.width,
            self.height,
            eye,
            target,
            fov,
            origin,
            axis_dir,
        );
        let start_angle = match project_mouse_onto_plane(
            x,
            y,
            self.width,
            self.height,
            eye,
            target,
            fov,
            origin,
            axis_dir,
        ) {
            Some(point) => angle_in_plane(point - origin, axis_dir),
            None => 0.0,
        };
        let gizmo_scale = gizmo_screen_scale(origin, self.editor_camera.eye());
        self.gizmo_drag = Some(GizmoDrag {
            tool: self.gizmo_tool,
            axis,
            axis_dir,
            origin,
            start_axis_point,
            start_angle,
            start,
            gizmo_scale,
        });
        true
    }

    /// Compute the node's new local transform for mouse position `(x, y)` during
    /// a gizmo drag, or `None` when not dragging. Reads only the camera + the
    /// captured drag start, so it is deterministic and unit-testable.
    pub fn gizmo_drag_to(&self, x: f64, y: f64) -> Option<TransformValues> {
        let drag = self.gizmo_drag.as_ref()?;
        let (eye, target, fov) = self.gizmo_camera();
        let mut result = drag.start;
        match drag.tool {
            GizmoTool::Move => {
                let cur = project_mouse_onto_axis(
                    x,
                    y,
                    self.width,
                    self.height,
                    eye,
                    target,
                    fov,
                    drag.origin,
                    drag.axis_dir,
                );
                let delta = cur - drag.start_axis_point;
                result.position[0] += delta.x;
                result.position[1] += delta.y;
                result.position[2] += delta.z;
            }
            GizmoTool::Scale => {
                let cur = project_mouse_onto_axis(
                    x,
                    y,
                    self.width,
                    self.height,
                    eye,
                    target,
                    fov,
                    drag.origin,
                    drag.axis_dir,
                );
                let moved = (cur - drag.start_axis_point).dot(drag.axis_dir);
                let factor = (1.0 + moved / drag.gizmo_scale.max(1e-3)).max(0.01);
                match drag.axis {
                    GizmoAxis::X => result.scale[0] *= factor,
                    GizmoAxis::Y => result.scale[1] *= factor,
                    GizmoAxis::Z => result.scale[2] *= factor,
                    GizmoAxis::None => {}
                }
            }
            GizmoTool::Rotate => {
                let point = project_mouse_onto_plane(
                    x,
                    y,
                    self.width,
                    self.height,
                    eye,
                    target,
                    fov,
                    drag.origin,
                    drag.axis_dir,
                )?;
                let angle = angle_in_plane(point - drag.origin, drag.axis_dir);
                let delta = angle - drag.start_angle;
                let start_rot = Quat::from_array(drag.start.rotation);
                let rot = (Quat::from_axis_angle(drag.axis_dir, delta) * start_rot).normalize();
                result.rotation = rot.to_array();
            }
        }
        Some(result)
    }

    /// End the current gizmo drag.
    pub fn end_gizmo_drag(&mut self) {
        self.gizmo_drag = None;
    }

    /// Position, size, and show/hide the gizmo axis boxes for the current
    /// selection. Called each frame before the engine tick (mirrors how the
    /// camera transform is pushed) so transform propagation never clobbers it.
    pub(super) fn update_gizmo(&mut self) {
        let placement = if self.gizmo_visible {
            self.selected_world_position()
                .map(|origin| (origin, gizmo_screen_scale(origin, self.editor_camera.eye())))
        } else {
            None
        };

        for (i, &entity) in self.gizmo_axes.iter().enumerate() {
            match placement {
                Some((origin, scale)) => {
                    let dir = [Vec3::X, Vec3::Y, Vec3::Z][i];
                    let thick = scale * GIZMO_THICKNESS;
                    // Unit cube stretched into a thin bar of length `scale` along
                    // its axis, centred halfway out from the origin.
                    let box_scale = Vec3::ONE * thick + dir * (scale - thick);
                    if let Some(transform) = self
                        .app
                        .world
                        .get_component_mut::<GlobalTransform3D>(entity)
                    {
                        transform.position = origin + dir * (scale * 0.5);
                        transform.rotation = Quat::IDENTITY;
                        transform.scale = box_scale;
                    }
                    if let Some(renderer) = self.app.world.get_component_mut::<MeshRenderer>(entity)
                    {
                        renderer.enabled = true;
                    }
                }
                None => {
                    if let Some(renderer) = self.app.world.get_component_mut::<MeshRenderer>(entity)
                    {
                        renderer.enabled = false;
                    }
                }
            }
        }
        for (i, &entity) in self.gizmo_tips.iter().enumerate() {
            match placement {
                Some((origin, scale)) => {
                    let dir = [Vec3::X, Vec3::Y, Vec3::Z][i];
                    if let Some(transform) = self
                        .app
                        .world
                        .get_component_mut::<GlobalTransform3D>(entity)
                    {
                        transform.position = origin + dir * scale;
                        transform.rotation = Quat::IDENTITY;
                        transform.scale = Vec3::splat(scale * 0.16);
                    }
                    if let Some(renderer) = self.app.world.get_component_mut::<MeshRenderer>(entity)
                    {
                        renderer.enabled = true;
                    }
                }
                None => {
                    if let Some(renderer) = self.app.world.get_component_mut::<MeshRenderer>(entity)
                    {
                        renderer.enabled = false;
                    }
                }
            }
        }
    }

    #[cfg(feature = "editor-package-acacia-render2d")]
    pub(super) fn draw_2d_gizmo(&self, frame: &mut [u8], rect: acacia_render2d::Rect2) {
        if !self.gizmo_visible {
            return;
        }
        let Some(origin) = self.selected_world_position() else {
            return;
        };
        let Some((x, y)) = world_point_to_screen_2d(
            rect,
            glam::Vec2::new(origin.x, origin.y),
            self.width,
            self.height,
        ) else {
            return;
        };
        let x_end = (x as f32 + EDITOR_GIZMO_2D_LENGTH_PX).round() as i32;
        let y_end = (y as f32 - EDITOR_GIZMO_2D_LENGTH_PX).round() as i32;
        let tip = EDITOR_GIZMO_2D_TIP_PX.round() as i32;
        draw_line(
            frame,
            self.width,
            self.height,
            (x, y),
            (x_end, y),
            EDITOR_GIZMO_2D_X,
        );
        draw_line(
            frame,
            self.width,
            self.height,
            (x_end, y),
            (x_end - tip, y - tip),
            EDITOR_GIZMO_2D_X,
        );
        draw_line(
            frame,
            self.width,
            self.height,
            (x_end, y),
            (x_end - tip, y + tip),
            EDITOR_GIZMO_2D_X,
        );
        draw_line(
            frame,
            self.width,
            self.height,
            (x, y),
            (x, y_end),
            EDITOR_GIZMO_2D_Y,
        );
        draw_line(
            frame,
            self.width,
            self.height,
            (x, y_end),
            (x - tip, y_end + tip),
            EDITOR_GIZMO_2D_Y,
        );
        draw_line(
            frame,
            self.width,
            self.height,
            (x, y_end),
            (x + tip, y_end + tip),
            EDITOR_GIZMO_2D_Y,
        );
        draw_cross(
            frame,
            self.width,
            self.height,
            x,
            y,
            4,
            EDITOR_GIZMO_2D_ORIGIN,
        );
    }
}
