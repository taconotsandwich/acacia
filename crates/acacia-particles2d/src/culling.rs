use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Entity, Rect};
use acacia_ecs::WorldTransform2D;
use acacia_render::render_texture_asset::{AssetTargets, CameraTargetTexture, resolve_camera_target_from};
use acacia_render2d::{Camera2D, Render2DSettings, ScreenSize, viewport_rect};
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
        settings: Render2DSettings,
        asset_targets: Option<&AssetTargets>,
        targets: Option<&acacia_gpu::RuntimeRenderTextureRegistry>,
    ) -> Option<Self> {
        let views: Vec<_> = cameras
            .into_iter()
            .filter_map(|(_, camera, transform)| {
                let target = match resolve_camera_target_from(camera.target_texture(), asset_targets, targets) {
                    CameraTargetTexture::Frame => screen.copied(),
                    CameraTargetTexture::RuntimeRenderTexture(bits) => {
                        acacia_rhi::Handle::<acacia_gpu::RuntimeRenderTextureEntry>::from_bits(bits)
                            .and_then(|handle| targets.and_then(|targets| targets.get(handle)))
                            .map(|target| ScreenSize::new(target.width, target.height))
                    }
                    CameraTargetTexture::NotReady => return None,
                };
                Some((
                    camera.culling_mask().value(),
                    transform.position().to_glam(),
                    target.map(|size| viewport_rect(&camera, transform.position().to_glam(), &size, &settings)),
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
            .is_none_or(|rect| rect.intersects_circle(center.to_script(), radius));
    }
    (distance, visible)
}
