macro_rules! world_view_visibility {
    ($test_visibility:vis) => {
use acacia_core::Entity;
use acacia_render3d::Camera3D;

use super::ViewportRenderer;
use super::display::sanitize_scale_factor;
use super::drawing::{scale_screen_rect, screen_rect_from_world_rect};

/// Target size used when mapping runtime camera previews into viewport pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
#[doc(hidden)]
$test_visibility struct ScreenCameraPreviewTarget {
    pub(super) size: [u32; 2],
    pub(super) scale_factor: f32,
}

impl ScreenCameraPreviewTarget {
    #[doc(hidden)]
    $test_visibility fn new(width: u32, height: u32, scale_factor: f64) -> Self {
        Self {
            size: [width.max(1), height.max(1)],
            scale_factor: sanitize_scale_factor(scale_factor) as f32,
        }
    }
}

impl ViewportRenderer {
    #[doc(hidden)]
    $test_visibility fn screen_camera_authoring_preview_rect(&self) -> Option<(Entity, [u32; 4])> {
        self.screen_camera_authoring_preview_target_rect()
            .and_then(|(entity, rect)| {
                visible_screen_rect(rect, self.width, self.height).map(|rect| (entity, rect))
            })
    }

    #[doc(hidden)]
    $test_visibility fn screen_camera_authoring_rect_for(&self, entity: Entity) -> Option<[u32; 4]> {
        self.screen_camera_authoring_rect_for_2d(entity)
            .or_else(|| self.screen_camera_authoring_rect_for_3d(entity))
    }

    #[doc(hidden)]
    $test_visibility fn screen_camera_preview_target(&self) -> ScreenCameraPreviewTarget {
        self.screen_camera_preview_target.unwrap_or_else(|| {
            ScreenCameraPreviewTarget::new(self.width, self.height, self.scale_factor)
        })
    }

    #[doc(hidden)]
    $test_visibility fn screen_camera_authoring_preview_target_rect(&self) -> Option<(Entity, [i32; 4])> {
        self.screen_camera_authoring_preview_rect_2d()
            .or_else(|| self.screen_camera_authoring_preview_rect_3d())
    }

    #[doc(hidden)]
    $test_visibility fn screen_camera_authoring_preview_rect_2d(&self) -> Option<(Entity, [i32; 4])> {
        let view_rect = self.editor_2d_view_rect()?;
        let target = self.screen_camera_preview_target();
        let (entity, camera_rect) = self
            .view_2d
            .as_ref()?
            .runtime_camera_bounds(&self.app.world, target.size)?;
        screen_rect_from_world_rect(view_rect, camera_rect, self.width, self.height)
            .map(|rect| (entity, rect))
    }

    #[doc(hidden)]
    $test_visibility fn screen_camera_authoring_rect_for_2d(&self, entity: Entity) -> Option<[u32; 4]> {
        let view_rect = self.editor_2d_view_rect()?;
        let target = self.screen_camera_preview_target();
        let camera_rect = self
            .view_2d
            .as_ref()?
            .camera_bounds(&self.app.world, entity, target.size)?;
        screen_rect_from_world_rect(view_rect, camera_rect, self.width, self.height)
            .and_then(|rect| visible_screen_rect(rect, self.width, self.height))
    }

    #[doc(hidden)]
    $test_visibility fn screen_camera_authoring_preview_rect_3d(&self) -> Option<(Entity, [i32; 4])> {
        let (entity, _) = self.active_camera3d()?;
        self.screen_camera_authoring_rect_for_3d_target(entity)
            .map(|rect| (entity, rect))
    }

    #[doc(hidden)]
    $test_visibility fn screen_camera_authoring_rect_for_3d_target(&self, entity: Entity) -> Option<[i32; 4]> {
        if entity == self.camera {
            return None;
        }
        let target = self.screen_camera_preview_target();
        let camera = self.app.world.get_component::<Camera3D>(entity)?;
        let rect = camera.viewport.pixel_rect(target.size[0], target.size[1]);
        let mapped = scale_screen_rect(
            [rect.x, rect.y, rect.width, rect.height],
            target.size[0],
            target.size[1],
            self.width,
            self.height,
        );
        (mapped[2] > 0 && mapped[3] > 0).then_some([
            mapped[0] as i32,
            mapped[1] as i32,
            mapped[2] as i32,
            mapped[3] as i32,
        ])
    }

    #[doc(hidden)]
    $test_visibility fn screen_camera_authoring_rect_for_3d(&self, entity: Entity) -> Option<[u32; 4]> {
        self.screen_camera_authoring_rect_for_3d_target(entity)
            .and_then(|rect| visible_screen_rect(rect, self.width, self.height))
    }

    #[doc(hidden)]
    $test_visibility fn update_screen_camera_authoring_preview(&mut self) {
        let target = self.screen_camera_preview_target();
        let preview = self.screen_camera_authoring_preview_target_rect().map(|(camera, rect)| {
            acacia_editor_host::world_view::extensions::WorldViewScreenPreview {
                camera, rect, target_size: target.size, scale_factor: target.scale_factor,
            }
        });
        for extension in &self.extensions {
            extension.set_screen_preview(&mut self.app.world, preview);
        }
    }

    #[doc(hidden)]
    $test_visibility fn clear_screen_camera_authoring_preview(&mut self) {
        for extension in &self.extensions {
            extension.set_screen_preview(&mut self.app.world, None);
        }
    }
}

#[doc(hidden)]
$test_visibility fn visible_screen_rect([x, y, w, h]: [i32; 4], width: u32, height: u32) -> Option<[u32; 4]> {
    if width == 0 || height == 0 || w <= 0 || h <= 0 {
        return None;
    }
    let left = x.max(0);
    let top = y.max(0);
    let right = x.saturating_add(w).min(width as i32);
    let bottom = y.saturating_add(h).min(height as i32);
    (right > left && bottom > top).then_some([
        left as u32,
        top as u32,
        (right - left) as u32,
        (bottom - top) as u32,
    ])
}
    };
}

#[cfg(feature = "test-support")]
world_view_visibility!(pub);
#[cfg(not(feature = "test-support"))]
world_view_visibility!(pub(crate));
