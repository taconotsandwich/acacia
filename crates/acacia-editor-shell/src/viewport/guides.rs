use acacia_ecs::GlobalTransform3D;
#[cfg(feature = "editor-package-acacia-rendering2d")]
use acacia_render::ScreenSize;
use acacia_render3d::Camera3D;

#[cfg(feature = "editor-package-acacia-ui")]
use super::drawing::draw_screen_rect;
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
        self.draw_light_guides(frame);
        #[cfg(feature = "editor-package-acacia-ui")]
        self.draw_canvas_guides(frame);
    }

    fn draw_camera_guides(&self, frame: &mut [u8]) {
        let selected = self.selected_entity();
        #[cfg(feature = "editor-package-acacia-rendering2d")]
        if let Some(rect) = self.editor_2d_view_rect() {
            let screen = ScreenSize {
                width: self.width,
                height: self.height,
            };
            let ppu = self
                .app
                .world
                .get_resource::<acacia_render2d::PixelsPerUnit>()
                .map(|ppu| *ppu)
                .unwrap_or_default();
            self.app
                .world
                .for_each_instance::<acacia_render2d::Camera2D>(|entity, camera| {
                    if entity == self.editor_camera_2d || !camera.enabled {
                        return;
                    }
                    let position = self.camera2d_position(entity);
                    let camera_rect =
                        acacia_render2d::viewport_rect(camera, position, &screen, &ppu);
                    let color = if Some(entity) == selected {
                        EDITOR_GUIDE_CAMERA_SELECTED
                    } else {
                        EDITOR_GUIDE_CAMERA
                    };
                    self.draw_world_rect_2d(frame, rect, camera_rect, color);
                });
            return;
        }

        let Some(view_proj) = self.editor_view_projection_3d() else {
            return;
        };
        self.app
            .world
            .for_each_instance::<Camera3D>(|entity, camera| {
                if entity == self.camera {
                    return;
                }
                let Some(transform) = self.app.world.get_component::<GlobalTransform3D>(entity)
                else {
                    return;
                };
                let color = if Some(entity) == selected {
                    EDITOR_GUIDE_CAMERA_SELECTED
                } else {
                    EDITOR_GUIDE_CAMERA
                };
                self.draw_camera3d_frustum(frame, camera, &transform, view_proj, color);
            });
    }

    #[cfg(feature = "editor-package-acacia-ui")]
    fn draw_canvas_guides(&self, frame: &mut [u8]) {
        let selected = self.selected_entity();
        self.app
            .world
            .for_each_instance::<acacia_ui::UICanvas>(|entity, canvas| {
                let selected_canvas = Some(entity) == selected;
                match canvas.mode {
                    acacia_ui::RenderMode::WorldSpace => {
                        let color = if selected_canvas {
                            EDITOR_GUIDE_CANVAS_SELECTED
                        } else {
                            EDITOR_GUIDE_CANVAS
                        };
                        #[cfg(feature = "editor-package-acacia-rendering2d")]
                        if let Some(rect) = self.editor_2d_view_rect() {
                            if let Some(transform) =
                                self.canvas_world_placement_transform_2d(canvas)
                            {
                                self.draw_canvas2d_rect(
                                    frame,
                                    rect,
                                    &transform,
                                    canvas.world_size,
                                    color,
                                );
                            }
                            return;
                        }
                        if let (Some(view_proj), Some(transform)) = (
                            self.editor_view_projection_3d(),
                            self.canvas_world_placement_transform_3d(canvas),
                        ) {
                            self.draw_canvas3d_rect(
                                frame,
                                &transform,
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
                            draw_screen_rect(frame, self.width, self.height, [x, y, w, h], color);
                        }
                    }
                }
            });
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
}

#[cfg(test)]
mod tests {
    #[test]
    fn guide_2d_and_3d_helpers_are_split_from_dispatch() {
        let viewport_root = include_str!("../viewport.rs");
        let dispatch = include_str!("guides.rs");
        let dispatch_exports = dispatch.split("#[cfg(test)]").next().unwrap();
        let guides2d = include_str!("guides2d.rs");
        let guides3d = include_str!("guides3d.rs");

        for module in ["mod guides2d;", "mod guides3d;"] {
            assert!(
                viewport_root.contains(module),
                "viewport module graph must declare `{module}`"
            );
        }
        for token in ["fn draw_canvas2d_rect", "fn draw_polyline_2d"] {
            assert!(guides2d.contains(token), "guides2d must own `{token}`");
            assert!(
                !dispatch_exports.contains(token),
                "guides dispatch must not own `{token}`"
            );
        }
        for token in [
            "fn editor_view_projection_3d",
            "fn draw_camera3d_frustum",
            "fn draw_light_guides",
        ] {
            assert!(guides3d.contains(token), "guides3d must own `{token}`");
            assert!(
                !dispatch_exports.contains(token),
                "guides dispatch must not own `{token}`"
            );
        }
    }
}
