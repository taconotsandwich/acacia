use acacia_gizmos::{gizmo_screen_scale, GizmoAxis, GizmoTool};
use acacia_loader::Handle;
use acacia_material::{MaterialStore, UnlitMaterial};
use acacia_mesh::{cube_mesh, Mesh};
use acacia_render::camera::{Camera3D, Projection};
use acacia_render::components::{MaterialId, MeshFilter, MeshRenderer};
use glam::{Quat, Vec3};

#[cfg(feature = "editor-package-acacia-render2d")]
use super::drawing::{draw_cross, draw_line, world_point_to_screen_2d};
use super::gizmo_drag::{hit_test_axis, GizmoCamera, GizmoDrag};
use super::ViewportRenderer;
use crate::viewport_contract::TransformValues;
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
    fn gizmo_camera(&self) -> GizmoCamera {
        let eye = self.editor_camera.eye();
        let target = self.editor_camera.target();
        let fov = match self.app.world.get_component::<Camera3D>(self.camera) {
            Some(camera) => match camera.projection {
                Projection::Perspective { fov_y, .. } => fov_y as f64,
                _ => std::f64::consts::FRAC_PI_4,
            },
            None => std::f64::consts::FRAC_PI_4,
        };
        GizmoCamera {
            eye: [eye.x as f64, eye.y as f64, eye.z as f64],
            target: [target.x as f64, target.y as f64, target.z as f64],
            fov,
            width: self.width,
            height: self.height,
        }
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
        hit_test_axis(origin, &self.gizmo_camera(), x, y)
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
        let Some(drag) = GizmoDrag::begin(
            self.gizmo_tool,
            axis,
            x,
            y,
            start,
            origin,
            &self.gizmo_camera(),
        ) else {
            return false;
        };
        self.gizmo_drag = Some(drag);
        true
    }

    /// Compute the node's new local transform for mouse position `(x, y)` during
    /// a gizmo drag, or `None` when not dragging. Reads only the camera + the
    /// captured drag start, so it is deterministic and unit-testable.
    pub fn gizmo_drag_to(&self, x: f64, y: f64) -> Option<TransformValues> {
        let drag = self.gizmo_drag.as_ref()?;
        drag.transform_at(x, y, &self.gizmo_camera())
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
