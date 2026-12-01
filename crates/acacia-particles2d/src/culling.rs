use acacia_core::Aabb2D;
use acacia_core::Entity;
use acacia_ecs::GlobalTransform2D;
use acacia_render2d::{Camera2D, PixelsPerUnit, ScreenSize, viewport_rect};
use glam::Vec2;

const NO_CAMERA: (Option<f32>, bool) = (None, true);

/// The camera views that can see a 2D emitter this frame.
pub(crate) struct CameraView2D {
    views: Vec<(u32, Vec2, Option<Aabb2D>)>,
}

impl CameraView2D {
    pub(crate) fn resolve(
        cameras: impl IntoIterator<Item = (Entity, Camera2D, GlobalTransform2D)>,
        screen: Option<&ScreenSize>,
        ppu: Option<&PixelsPerUnit>,
        targets: Option<&acacia_gpu::RenderTextureRegistry>,
    ) -> Option<Self> {
        let ppu = ppu.copied().unwrap_or_default();
        let views: Vec<_> = cameras
            .into_iter()
            .map(|(_, camera, transform)| {
                let target = if camera.target_texture == 0 {
                    screen.copied()
                } else {
                    let handle: acacia_gpu::Handle<acacia_gpu::RenderTexture> =
                        acacia_gpu::Handle::from_bits(camera.target_texture);
                    targets
                        .and_then(|targets| targets.get(handle))
                        .map(|target| ScreenSize {
                            width: target.width,
                            height: target.height,
                        })
                };
                (
                    camera.culling_mask,
                    transform.position,
                    target.map(|size| viewport_rect(&camera, transform.position, &size, &ppu)),
                )
            })
            .collect();
        (!views.is_empty()).then_some(Self { views })
    }
}

pub(crate) fn emitter_lod_inputs_2d(
    view: Option<&CameraView2D>,
    center: Vec2,
    radius: f32,
    layers: u32,
) -> (Option<f32>, bool) {
    let Some(view) = view else {
        return NO_CAMERA;
    };
    let mut distance: Option<f32> = None;
    let mut visible = false;
    for (mask, position, viewport) in &view.views {
        if mask & layers == 0 {
            continue;
        }
        let candidate = center.distance(*position);
        distance = Some(distance.map_or(candidate, |current| current.min(candidate)));
        visible |= viewport
            .as_ref()
            .is_none_or(|rect| circle_overlaps_rect(rect, center, radius));
    }
    (distance, visible)
}

/// Whether the circle `(center, radius)` overlaps `rect`, by measuring the
/// closest point of the rect to the circle's center.
///
/// Written out rather than widening the circle into a [`Aabb2D`] and calling
/// [`Aabb2D::intersects`], which is a strict (open) overlap test: a zero-radius
/// emitter — one that has not spawned yet — would degenerate to an empty rect
/// and test as off-screen even when it sits under the camera.
pub(crate) fn circle_overlaps_rect(rect: &Aabb2D, center: Vec2, radius: f32) -> bool {
    let closest = center.clamp(rect.min, rect.max);
    (center - closest).length_squared() <= radius * radius
}
