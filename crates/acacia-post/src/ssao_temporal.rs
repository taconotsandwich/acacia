//! Persistent cross-frame state and reprojection math for SSAO temporal
//! accumulation.
//!
//! The render graph is rebuilt and its transient textures are reallocated every
//! frame, so the previous frame's resolved AO and depth must be parked outside
//! the graph. [`SsaoTemporalState`] owns those persistent textures plus the
//! previous view-projection matrix for one camera view, in the view's
//! [`ViewState`](acacia_render::ViewState): each view resolves against its own
//! previous frame, never another camera's.
//!
//! The state uses interior mutability ([`std::sync::Mutex`]) because the
//! render-graph pass closures only hold it shared: the SSAO passes lazily
//! allocate the persistent textures (they need `res.gpu` at execution time) and
//! write next-frame history into them through it.
//!
//! A graph built outside a camera view, with no
//! [`CurrentViewHistory`](acacia_render::CurrentViewHistory), takes the
//! non-temporal pipeline (`ssao` -> `ssao_blur`). This is what keeps every
//! existing single-frame test byte-identical: those tests never render a view,
//! so they never see a temporal-resolve or history-population pass.

use std::sync::{Arc, Mutex};

use acacia_ecs::World;
use acacia_gpu::api::{Texture, TextureDescriptor};
use acacia_gpu::{Extent3d, GpuDevice, GpuError, TextureDimension, TextureFormat, TextureUsages};
use acacia_render::CurrentViewHistory;
use glam::{Mat4, Vec2, Vec3};

/// Half-resolution down-scale applied to AO targets (must match the
/// `write_color_scaled(..., 0.5)` calls in the SSAO feature).
pub(crate) const AO_SCALE: f32 = 0.5;

/// Disocclusion rejection tolerance for the temporal resolve, expressed as a
/// fraction of the reprojected point's distance from the camera. History is
/// rejected when the reprojected and stored previous world positions disagree
/// by more than this. 10% comfortably accepts sub-pixel reprojection error
/// while rejecting genuine depth discontinuities (a foreground object newly
/// occluding a background surface).
pub(crate) const DISOCCLUSION_TOLERANCE: f32 = 0.1;

/// Mutable interior of [`SsaoTemporalState`].
struct SsaoTemporalInner {
    /// Previous frame's resolved AO, half-resolution `R32Float`.
    ao_history: Option<Texture>,
    /// Previous frame's linear depth, full-resolution `R32Float`.
    prev_depth: Option<Texture>,
    /// Previous frame's `view * projection` matrix.
    prev_view_proj: Mat4,
    /// Whether `ao_history`/`prev_depth`/`prev_view_proj` hold a valid prior
    /// frame at the recorded `(width, height)`.
    has_history: bool,
    /// Full-resolution dimensions the persistent textures were allocated for.
    /// A viewport-size change invalidates history (see [`Self::ensure_size`]).
    width: u32,
    height: u32,
}

impl SsaoTemporalInner {
    fn new() -> Self {
        Self {
            ao_history: None,
            prev_depth: None,
            prev_view_proj: Mat4::IDENTITY,
            has_history: false,
            width: 0,
            height: 0,
        }
    }
}

/// Snapshot of the temporal state taken at graph-build time.
///
/// `build` runs before `execute`, so the feature reads this snapshot to decide
/// whether to wire the temporal-resolve pass, then the pass closures mutate the
/// live state during execution.
#[derive(Debug, Clone, Copy)]
pub(crate) struct TemporalBuildState {
    /// A valid prior-frame history exists at `(width, height)`.
    pub has_history: bool,
    /// Full-resolution dimensions the persistent textures were last allocated
    /// for (0 when never allocated).
    pub width: u32,
    pub height: u32,
}

/// The SSAO temporal-accumulation state of one camera view, which the view's
/// [`ViewState`](acacia_render::ViewState) holds for as long as it renders.
pub struct SsaoTemporalState {
    inner: Mutex<SsaoTemporalInner>,
}

impl Default for SsaoTemporalState {
    fn default() -> Self {
        Self::new()
    }
}

impl SsaoTemporalState {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(SsaoTemporalInner::new()),
        }
    }

    /// The state of the view being rendered, and whether it holds a history
    /// of the frame before at `width` x `height` to resolve against. A graph
    /// built outside a camera view has no state.
    pub(crate) fn of_view(world: &World, width: u32, height: u32) -> (Option<Arc<Self>>, bool) {
        let Some(history) = world.get_resource::<CurrentViewHistory>() else {
            return (None, false);
        };
        let state = history.state().get_or_default::<Self>();
        let bs = state.build_state();
        let resolves =
            history.is_valid() && bs.has_history && bs.width == width && bs.height == height;
        (Some(state), resolves)
    }

    /// Read the build-time snapshot used to decide the per-frame graph shape.
    pub(crate) fn build_state(&self) -> TemporalBuildState {
        let inner = self.inner.lock().expect("ssao temporal state poisoned");
        TemporalBuildState {
            has_history: inner.has_history,
            width: inner.width,
            height: inner.height,
        }
    }

    /// Ensure the persistent textures exist at the requested full-resolution
    /// size, reallocating (and invalidating history) on a size change. Returns
    /// clones of the `ao_history` (half-res) and `prev_depth` (full-res)
    /// textures for binding this frame.
    ///
    /// Allocation happens here rather than at build time because only the pass
    /// execution context exposes the GPU device.
    pub(crate) fn ensure_size(
        &self,
        gpu: &GpuDevice,
        full_width: u32,
        full_height: u32,
    ) -> Result<(Texture, Texture), GpuError> {
        let mut inner = self.inner.lock().expect("ssao temporal state poisoned");

        let size_changed = inner.width != full_width || inner.height != full_height;
        if size_changed || inner.ao_history.is_none() || inner.prev_depth.is_none() {
            let half_width = ((full_width as f32 * AO_SCALE) as u32).max(1);
            let half_height = ((full_height as f32 * AO_SCALE) as u32).max(1);

            inner.ao_history = Some(create_r32(gpu, "ssao_ao_history", half_width, half_height)?);
            inner.prev_depth = Some(create_r32(gpu, "ssao_prev_depth", full_width, full_height)?);
            inner.width = full_width;
            inner.height = full_height;
            // Freshly (re)allocated textures contain no valid prior frame.
            inner.has_history = false;
        }

        Ok((
            inner
                .ao_history
                .as_ref()
                .expect("history allocated")
                .clone(),
            inner
                .prev_depth
                .as_ref()
                .expect("history allocated")
                .clone(),
        ))
    }

    /// Record that a full frame of history has been populated: store the
    /// current frame's `view * projection` and flag history as valid for the
    /// next frame's reprojection.
    pub(crate) fn record_history(&self, view_proj: Mat4) {
        let mut inner = self.inner.lock().expect("ssao temporal state poisoned");
        inner.prev_view_proj = view_proj;
        inner.has_history = true;
    }

    /// Previous frame's `view * projection`, for the temporal uniform.
    pub(crate) fn prev_view_proj(&self) -> Mat4 {
        self.inner
            .lock()
            .expect("ssao temporal state poisoned")
            .prev_view_proj
    }

    /// A clone of the persistent `ao_history` texture (the most recently
    /// resolved AO, half-resolution `R32Float`), or `None` if no frame has been
    /// populated yet.
    ///
    /// The history copy is a verbatim R32 copy of the resolved AO (it is taken
    /// *before* the bilateral blur), so this is the unblurred resolved AO — the
    /// signal multi-frame tests inspect to verify accumulation, blending, and
    /// disocclusion rejection. The returned [`Texture`] is created with
    /// `COPY_SRC`, so callers can copy it to a staging buffer for readback.
    pub fn history_texture(&self) -> Option<Texture> {
        self.inner
            .lock()
            .expect("ssao temporal state poisoned")
            .ao_history
            .clone()
    }

    /// Mark the state as holding a history at `width` x `height`, as after a
    /// frame rendered at that size, without a GPU to allocate it on.
    #[cfg(test)]
    pub(crate) fn seed_history(&self, width: u32, height: u32) {
        let mut inner = self.inner.lock().expect("ssao temporal state poisoned");
        inner.width = width;
        inner.height = height;
        inner.has_history = true;
    }
}

fn create_r32(gpu: &GpuDevice, label: &str, width: u32, height: u32) -> Result<Texture, GpuError> {
    gpu.create_texture(&TextureDescriptor {
        label: Some(label),
        size: Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: TextureFormat::R32Float,
        // Sampled by the temporal-resolve pass and written by the
        // history-population copy dispatch; COPY_DST lets tests seed it.
        usage: TextureUsages::TEXTURE_BINDING
            | TextureUsages::STORAGE_BINDING
            | TextureUsages::COPY_DST
            | TextureUsages::COPY_SRC,
        view_formats: &[],
    })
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
