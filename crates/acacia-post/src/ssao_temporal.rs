//! Persistent cross-frame state and reprojection math for SSAO temporal
//! accumulation.

use std::sync::Arc;

use acacia_ecs::World;
use acacia_gpu::api::Texture;
use acacia_gpu::{GpuDevice, GpuError};
use acacia_render::CurrentViewHistory;
use acacia_rhi::TextureFormat;
use glam::{Mat4, Vec2, Vec3};

pub(crate) use crate::temporal::TemporalBuildState;
use crate::temporal::TemporalHistoryState;

/// Half-resolution down-scale applied to AO targets (must match the
/// `write_color_scaled(..., 0.5)` calls in the SSAO feature).
pub(crate) const AO_SCALE: f32 = 0.5;

/// Disocclusion rejection tolerance for the temporal resolve, expressed as a
/// fraction of the reprojected point's distance from the camera.
pub(crate) const DISOCCLUSION_TOLERANCE: f32 = 0.1;

/// The SSAO temporal-accumulation state of one camera view, which the view's
/// [`ViewState`](acacia_render::ViewState) holds for as long as it renders.
pub struct SsaoTemporalState {
    inner: TemporalHistoryState<()>,
}

impl Default for SsaoTemporalState {
    fn default() -> Self {
        Self::new()
    }
}

impl SsaoTemporalState {
    pub fn new() -> Self {
        Self {
            inner: TemporalHistoryState::new("ssao temporal state poisoned"),
        }
    }

    pub(crate) fn of_view(world: &World, width: u32, height: u32) -> (Option<Arc<Self>>, bool) {
        let Some(history) = world.get_resource::<CurrentViewHistory>() else {
            return (None, false);
        };
        let state = history.state().get_or_default::<Self>();
        let bs = state.build_state();
        let resolves = history.is_valid() && bs.has_history && bs.width == width && bs.height == height;
        (Some(state), resolves)
    }

    pub(crate) fn build_state(&self) -> TemporalBuildState {
        self.inner.build_state()
    }

    pub(crate) fn ensure_size(
        &self,
        gpu: &GpuDevice,
        full_width: u32,
        full_height: u32,
    ) -> Result<(Texture, Texture), GpuError> {
        self.inner.ensure_size(
            gpu,
            full_width,
            full_height,
            "ssao_ao_history",
            TextureFormat::R32Float,
            AO_SCALE,
            "ssao_prev_depth",
        )
    }

    pub(crate) fn record_history(&self, view_proj: Mat4) {
        self.inner.record_history(view_proj);
    }

    pub(crate) fn prev_view_proj(&self) -> Mat4 {
        self.inner.prev_view_proj()
    }

    pub fn history_texture(&self) -> Option<Texture> {
        self.inner.history_texture()
    }

    #[cfg(test)]
    pub(crate) fn seed_history(&self, width: u32, height: u32) {
        self.inner.seed_history(width, height);
    }
}

/// Result of reprojecting a world position into a previous frame.
#[derive(Debug, Clone, Copy)]
pub struct Reprojection {
    /// Previous-frame UV (only meaningful when `!offscreen && !behind`).
    pub prev_uv: Vec2,
    /// The reprojected point is behind the previous camera (`clip.w <= 0`).
    pub behind: bool,
    /// The reprojected UV falls outside `[0, 1]^2`.
    pub offscreen: bool,
}

impl Reprojection {
    /// History must be rejected (current AO used) when the point is behind the
    /// previous camera or its reprojection is off-screen.
    pub fn rejected(&self) -> bool {
        self.behind || self.offscreen
    }
}

/// Reproject a world-space position into a previous frame's UV using that
/// frame's `view * projection`.
///
/// This is the exact Rust mirror of the reprojection in
/// `shaders/post/ssao_temporal.wgsl`: project to clip space, perspective
/// divide, then map NDC `[-1, 1]` to UV `[0, 1]` with `ndc_to_uv` of
/// `shaders/common/screen_uv.wgsl`, whose UV y runs down where NDC y runs up.
/// Used by the CPU property test to validate the math against analytic
/// expectations.
pub fn reproject_to_prev_uv(world_pos: Vec3, prev_view_proj: Mat4) -> Reprojection {
    let clip = prev_view_proj * world_pos.extend(1.0);
    if clip.w <= 0.0 {
        return Reprojection {
            prev_uv: Vec2::ZERO,
            behind: true,
            offscreen: true,
        };
    }
    let ndc = clip.truncate() / clip.w;
    let prev_uv = Vec2::new(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    let offscreen = prev_uv.x < 0.0 || prev_uv.x > 1.0 || prev_uv.y < 0.0 || prev_uv.y > 1.0;
    Reprojection {
        prev_uv,
        behind: false,
        offscreen,
    }
}

/// Unproject a UV + NDC depth back to world space using an inverse
/// view-projection. Rust mirror of `unproject` in the temporal shader, mapping
/// UV to NDC with `uv_to_ndc` of `shaders/common/screen_uv.wgsl`, the inverse
/// of [`reproject_to_prev_uv`]'s mapping, so the two compose to the identity on
/// static cameras.
pub fn unproject_to_world(inv_view_proj: Mat4, uv: Vec2, depth: f32) -> Vec3 {
    let ndc = glam::Vec4::new(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, depth, 1.0);
    let world = inv_view_proj * ndc;
    world.truncate() / world.w
}

#[cfg(test)]
#[path = "tests/ssao_temporal/mod.rs"]
mod tests;
