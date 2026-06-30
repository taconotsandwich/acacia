#[cfg(all(
    feature = "editor-package-acacia-render2d",
    feature = "editor-package-acacia-ui"
))]
use acacia_ecs::GlobalTransform2D;
use acacia_ecs::GlobalTransform3D;
use acacia_render::camera::{Camera3D, Projection};
use acacia_render::ScreenSize;
#[cfg(feature = "editor-package-acacia-render2d")]
use glam::Vec2;
use glam::{Mat4, Vec3};

use super::drawing::{
    draw_line, draw_polyline, draw_projected_polyline, draw_screen_rect, project_world_point,
};
use super::ViewportRenderer;

const EDITOR_GUIDE_CAMERA: [u8; 4] = [86, 166, 255, 190];
const EDITOR_GUIDE_CAMERA_SELECTED: [u8; 4] = [122, 210, 255, 255];
#[cfg(feature = "editor-package-acacia-ui")]
const EDITOR_GUIDE_CANVAS: [u8; 4] = [54, 230, 190, 185];
#[cfg(feature = "editor-package-acacia-ui")]
const EDITOR_GUIDE_CANVAS_SELECTED: [u8; 4] = [110, 255, 218, 255];
#[cfg(feature = "editor-package-acacia-ui")]
const EDITOR_GUIDE_SCREEN_CANVAS: [u8; 4] = [54, 230, 190, 130];

impl ViewportRenderer {
    pub(super) fn draw_authoring_guides(&self, frame: &mut [u8]) {
        self.draw_camera_guides(frame);
        #[cfg(feature = "editor-package-acacia-ui")]
        self.draw_canvas_guides(frame);
    }

    fn draw_camera_guides(&self, frame: &mut [u8]) {
        let selected = self.selected_entity();
        #[cfg(feature = "editor-package-acacia-render2d")]
        if let Some(rect) = self.editor_2d_view_rect() {
            let screen = ScreenSize {
                width: self.width,
                height: self.height,
            };
            let ppu = self
                .app
                .world
                .get_resource::<acacia_render2d::PixelsPerUnit>()
                .copied()
                .unwrap_or_default();
            for (entity, camera) in self
                .app
                .world
                .iter_all_instances::<acacia_render2d::Camera2D>()
            {
                if entity == self.editor_camera_2d || !camera.enabled {
                    continue;
                }
                let position = self.camera2d_position(entity);
                let camera_rect = acacia_render2d::viewport_rect(&camera, position, &screen, &ppu);
                let color = if Some(entity) == selected {
                    EDITOR_GUIDE_CAMERA_SELECTED
                } else {
                    EDITOR_GUIDE_CAMERA
                };
                self.draw_world_rect_2d(frame, rect, camera_rect, color);
            }
            return;
        }

        let Some(view_proj) = self.editor_view_projection_3d() else {
            return;
        };
        let width = self.width.max(1) as f32;
        let height = self.height.max(1) as f32;
        for (entity, camera) in self.app.world.iter_all_instances::<Camera3D>() {
            if entity == self.camera {
                continue;
            }
            let Some(transform) = self.app.world.get_component::<GlobalTransform3D>(entity) else {
                continue;
            };
            let color = if Some(entity) == selected {
                EDITOR_GUIDE_CAMERA_SELECTED
            } else {
                EDITOR_GUIDE_CAMERA
            };
            self.draw_camera3d_frustum(frame, camera, transform, view_proj, width, height, color);
        }
    }

    #[cfg(feature = "editor-package-acacia-ui")]
    fn draw_canvas_guides(&self, frame: &mut [u8]) {
        let selected = self.selected_entity();
        for (entity, canvas) in self.app.world.iter_all_instances::<acacia_ui::UICanvas>() {
            let selected_canvas = Some(entity) == selected;
            match canvas.mode {
                acacia_ui::RenderMode::WorldSpace => {
                    let color = if selected_canvas {
                        EDITOR_GUIDE_CANVAS_SELECTED
                    } else {
                        EDITOR_GUIDE_CANVAS
                    };
                    #[cfg(feature = "editor-package-acacia-render2d")]
                    if let Some(rect) = self.editor_2d_view_rect() {
                        if let Some(transform) = self.canvas_world_placement_transform_2d(canvas) {
                            self.draw_canvas2d_rect(
                                frame,
                                rect,
                                transform,
                                canvas.world_size,
                                color,
                            );
                        }
                        continue;
                    }
                    if let (Some(view_proj), Some(transform)) = (
                        self.editor_view_projection_3d(),
                        self.canvas_world_placement_transform_3d(canvas),
                    ) {
                        self.draw_canvas3d_rect(
                            frame,
                            transform,
                            canvas.world_size,
                            view_proj,
                            color,
                        );
                    }
                }
                acacia_ui::RenderMode::ScreenSpaceOverlay
                | acacia_ui::RenderMode::ScreenSpaceCamera => {
                    let color = if selected_canvas {
                        EDITOR_GUIDE_CANVAS_SELECTED
                    } else {
                        EDITOR_GUIDE_SCREEN_CANVAS
                    };
                    if let Some([x, y, w, h]) = self.screen_canvas_authoring_rect(canvas) {
                        draw_screen_rect(frame, self.width, self.height, x, y, w, h, color);
                    }
                }
            }
        }
    }

    #[cfg(feature = "editor-package-acacia-ui")]
    pub(super) fn screen_canvas_authoring_rect(
        &self,
        canvas: &acacia_ui::UICanvas,
    ) -> Option<[u32; 4]> {
        match canvas.mode {
            acacia_ui::RenderMode::ScreenSpaceOverlay => self
                .screen_camera_authoring_preview_rect()
                .map(|(_, rect)| rect)
                .or_else(|| self.viewport_authoring_frame_rect()),
            acacia_ui::RenderMode::ScreenSpaceCamera => canvas
                .target_camera
                .and_then(|camera| self.screen_camera_authoring_rect_for(camera)),
            acacia_ui::RenderMode::WorldSpace => None,
        }
    }

    #[cfg(feature = "editor-package-acacia-ui")]
    pub(super) fn viewport_authoring_frame_rect(&self) -> Option<[u32; 4]> {
        if self.width < 3 || self.height < 3 {
            return None;
        }
        Some([
            4.min(self.width - 1),
            4.min(self.height - 1),
            self.width.saturating_sub(9).max(1),
            self.height.saturating_sub(9).max(1),
        ])
    }

    fn editor_view_projection_3d(&self) -> Option<Mat4> {
        let width = self.width.max(1) as f32;
        let height = self.height.max(1) as f32;
        let aspect = width / height;
        let camera_transform = self.editor_camera.global_transform();
        let camera = self.app.world.get_component::<Camera3D>(self.camera);
        let projection = match camera {
            Some(camera) => match &camera.projection {
                Projection::Perspective {
                    fov_y, near, far, ..
                } => Mat4::perspective_rh(*fov_y, aspect, *near, *far),
                _ => camera.projection_matrix(),
            },
            None => Mat4::perspective_rh(std::f32::consts::FRAC_PI_4, aspect, 0.1, 1000.0),
        };
        let view = camera
            .map(|camera| camera.view_matrix(&camera_transform))
            .unwrap_or_else(|| {
                Mat4::look_at_rh(
                    camera_transform.position,
                    self.editor_camera.target(),
                    camera_transform.rotation * Vec3::Y,
                )
            });
        Some(projection * view)
    }

    #[cfg(feature = "editor-package-acacia-render2d")]
    fn draw_world_rect_2d(
        &self,
        frame: &mut [u8],
        view_rect: acacia_render2d::Rect2,
        rect: acacia_render2d::Rect2,
        color: [u8; 4],
    ) {
        let corners = [
            Vec2::new(rect.min.x, rect.min.y),
            Vec2::new(rect.max.x, rect.min.y),
            Vec2::new(rect.max.x, rect.max.y),
            Vec2::new(rect.min.x, rect.max.y),
        ];
        self.draw_polyline_2d(frame, view_rect, &corners, color);
    }

    #[cfg(all(
        feature = "editor-package-acacia-render2d",
        feature = "editor-package-acacia-ui"
    ))]
    fn draw_canvas2d_rect(
        &self,
        frame: &mut [u8],
        view_rect: acacia_render2d::Rect2,
        transform: &GlobalTransform2D,
        world_size: [f32; 2],
        color: [u8; 4],
    ) {
        let half = Vec2::new(world_size[0].max(0.0001), world_size[1].max(0.0001)) * 0.5;
        let local = [
            Vec2::new(-half.x, -half.y),
            Vec2::new(half.x, -half.y),
            Vec2::new(half.x, half.y),
            Vec2::new(-half.x, half.y),
        ];
        let cos_r = transform.rotation.cos();
        let sin_r = transform.rotation.sin();
        let corners = local.map(|point| {
            let scaled = point * transform.scale;
            Vec2::new(
                transform.position.x + scaled.x * cos_r - scaled.y * sin_r,
                transform.position.y + scaled.x * sin_r + scaled.y * cos_r,
            )
        });
        self.draw_polyline_2d(frame, view_rect, &corners, color);
    }

    #[cfg(feature = "editor-package-acacia-render2d")]
    fn draw_polyline_2d(
        &self,
        frame: &mut [u8],
        view_rect: acacia_render2d::Rect2,
        points: &[Vec2; 4],
        color: [u8; 4],
    ) {
        let projected = points.map(|point| {
            let x = ((point.x - view_rect.min.x) / view_rect.width() * self.width.max(1) as f32)
                .round() as i32;
            let y = ((view_rect.max.y - point.y) / view_rect.height() * self.height.max(1) as f32)
                .round() as i32;
            (x, y)
        });
        draw_polyline(frame, self.width, self.height, &projected, color);
    }

    #[cfg(feature = "editor-package-acacia-ui")]
    fn draw_canvas3d_rect(
        &self,
        frame: &mut [u8],
        transform: &GlobalTransform3D,
        world_size: [f32; 2],
        view_proj: Mat4,
        color: [u8; 4],
    ) {
        let half_w = world_size[0].max(0.0001) * 0.5;
        let half_h = world_size[1].max(0.0001) * 0.5;
        let local = [
            Vec3::new(-half_w, -half_h, 0.0),
            Vec3::new(half_w, -half_h, 0.0),
            Vec3::new(half_w, half_h, 0.0),
            Vec3::new(-half_w, half_h, 0.0),
        ];
        let points = local.map(|point| {
            let world = transform.position + transform.rotation * (point * transform.scale);
            project_world_point(
                world,
                view_proj,
                self.width.max(1) as f32,
                self.height.max(1) as f32,
            )
        });
        draw_projected_polyline(frame, self.width, self.height, &points, color);
    }

    fn draw_camera3d_frustum(
        &self,
        frame: &mut [u8],
        camera: &Camera3D,
        transform: &GlobalTransform3D,
        editor_view_proj: Mat4,
        width: f32,
        height: f32,
        color: [u8; 4],
    ) {
        let camera_view_proj = camera.projection_matrix() * camera.view_matrix(transform);
        let inv = camera_view_proj.inverse();
        let corners = [
            Vec3::new(-1.0, -1.0, 0.0),
            Vec3::new(1.0, -1.0, 0.0),
            Vec3::new(1.0, 1.0, 0.0),
            Vec3::new(-1.0, 1.0, 0.0),
            Vec3::new(-1.0, -1.0, 1.0),
            Vec3::new(1.0, -1.0, 1.0),
            Vec3::new(1.0, 1.0, 1.0),
            Vec3::new(-1.0, 1.0, 1.0),
        ];
        let projected = corners.map(|corner| {
            project_world_point(inv.project_point3(corner), editor_view_proj, width, height)
        });
        const EDGES: [(usize, usize); 12] = [
            (0, 1),
            (1, 2),
            (2, 3),
            (3, 0),
            (4, 5),
            (5, 6),
            (6, 7),
            (7, 4),
            (0, 4),
            (1, 5),
            (2, 6),
            (3, 7),
        ];
        for (a, b) in EDGES {
            if let (Some(a), Some(b)) = (projected[a], projected[b]) {
                draw_line(frame, self.width, self.height, a, b, color);
            }
        }
    }
}
