#[cfg(test)]
#[path = "../tests/viewport/guides/mod.rs"]
mod tests;

macro_rules! world_view_visibility {
    ($test_visibility:vis) => {
use acacia_ecs::{Active, GlobalTransform3D};
#[cfg(feature = "rendering2d")]
use acacia_render::ScreenSize;
use acacia_render3d::Camera3D;

use super::ViewportRenderer;
use super::drawing::OverlayMarks;

#[doc(hidden)]
$test_visibility const EDITOR_GUIDE_CAMERA: [u8; 4] = [86, 166, 255, 190];
#[doc(hidden)]
$test_visibility const EDITOR_GUIDE_CAMERA_SELECTED: [u8; 4] = [122, 210, 255, 255];

impl ViewportRenderer {
    #[doc(hidden)]
    $test_visibility fn draw_authoring_guides(&self, marks: &mut OverlayMarks) {
        self.draw_camera_guides(marks);
        self.draw_light_guides(marks);
        let mut painter = super::extension_context::GuidePainter::new(self, marks);
        self.draw_extension_guides(&mut painter);
    }

    #[doc(hidden)]

    $test_visibility fn draw_camera_guides(&self, marks: &mut OverlayMarks) {
        let selected = self.selected_entity();
        #[cfg(feature = "rendering2d")]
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
                .for_each_instance::<acacia_render2d::Camera2D>(Active, |entity, camera| {
                    if entity == self.editor_camera_2d {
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
                    self.draw_world_rect_2d(marks, rect, camera_rect, color);
                });
            return;
        }

        let view_proj = self.editor_view_projection_3d();
        self.app
            .world
            .for_each_instance::<Camera3D>(Active, |entity, camera| {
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
                self.draw_camera3d_frustum(marks, camera, &transform, view_proj, color);
            });
    }





    #[doc(hidden)]





    $test_visibility fn viewport_authoring_frame_rect(&self) -> Option<[u32; 4]> {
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


    };
}

#[cfg(feature = "test-support")]
world_view_visibility!(pub);
#[cfg(not(feature = "test-support"))]
world_view_visibility!(pub(crate));
