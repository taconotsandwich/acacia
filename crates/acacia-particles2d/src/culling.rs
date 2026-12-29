use acacia_core::Entity;
use acacia_core::Rect;
use acacia_ecs::WorldTransform2D;
use acacia_render::render_texture_asset::{AssetTargets, CameraTargetTexture, resolve_camera_target_from};
use acacia_render2d::{Camera2D, PixelsPerUnit, ScreenSize, viewport_rect};
use glam::Vec2;

const NO_CAMERA: (Option<f32>, bool) = (None, true);

/// The camera views that can see a 2D emitter this frame.
pub(crate) struct CameraView2D {
    views: Vec<(u32, Vec2, Option<Rect>)>,
}

impl CameraView2D {
    pub(crate) fn resolve(
        cameras: impl IntoIterator<Item = (Entity, Camera2D, WorldTransform2D)>,
        screen: Option<&ScreenSize>,
        ppu: Option<&PixelsPerUnit>,
        asset_targets: Option<&AssetTargets>,
        targets: Option<&acacia_gpu::RenderTextureRegistry>,
    ) -> Option<Self> {
        let ppu = ppu.copied().unwrap_or_default();
        let views: Vec<_> = cameras
            .into_iter()
            .filter_map(|(_, camera, transform)| {
                let target = match resolve_camera_target_from(camera.target_texture(), asset_targets, targets) {
                    CameraTargetTexture::Frame => screen.copied(),
                    CameraTargetTexture::RenderTexture(bits) => {
                        acacia_rhi::Handle::<acacia_gpu::RenderTextureEntry>::from_bits(bits)
                            .and_then(|handle| targets.and_then(|targets| targets.get(handle)))
                            .map(|target| ScreenSize::new(target.width, target.height))
                    }
                    CameraTargetTexture::NotReady => return None,
                };
                Some((
                    camera.culling_mask().value(),
                    transform.position(),
                    target.map(|size| viewport_rect(&camera, transform.position(), &size, &ppu)),
                ))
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
            .is_none_or(|rect| rect.intersects_circle(center, radius));
    }
    (distance, visible)
}
