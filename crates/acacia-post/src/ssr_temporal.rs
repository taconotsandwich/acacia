//! Persistent cross-frame state for screen-space-reflection (SSR) temporal
//! accumulation.
//!
//! Like the SSAO temporal pipeline, the render graph is rebuilt and its
//! transient textures are reallocated every frame, so the previous frame's
//! resolved reflection colour and depth must be parked outside the graph.
//! [`SsrTemporalState`] owns those persistent textures plus the previous
//! view-projection matrix for one camera view, in the view's
//! [`ViewState`](acacia_render::ViewState): each view resolves against its own
//! previous frame, never another camera's.
//!
//! The state uses interior mutability ([`std::sync::Mutex`]) because the
//! render-graph pass closures only hold it shared: the SSR passes lazily
//! allocate the persistent textures (they need `res.gpu` at execution time)
//! and write next-frame history into them through it.
//!
//! A graph built outside a camera view, with no
//! [`CurrentViewHistory`](acacia_render::CurrentViewHistory), behaves exactly
//! as the non-temporal pipeline (`ssr_hiz` -> `ssr` -> `ssr_composite`). That
//! is what keeps every existing single-frame test byte-identical: those tests
//! never render a view, so they never see a temporal-resolve or
//! history-population pass.
//!
//! The CPU reprojection math (`reproject_to_prev_uv`, `unproject_to_world`,
//! [`Reprojection`]) is shared verbatim with the SSAO temporal module rather
//! than duplicated here; the SSR temporal shader uses the identical NDC<->UV
//! convention.

use std::sync::{Arc, Mutex};

use acacia_ecs::World;
use acacia_gpu::api::{Texture, TextureDescriptor};
use acacia_gpu::{Extent3d, GpuDevice, GpuError, TextureDimension, TextureFormat, TextureUsages};
use acacia_render::CurrentViewHistory;
use glam::Mat4;

/// Disocclusion rejection tolerance for the SSR temporal resolve, expressed as
/// a fraction of the reprojected point's distance from the camera. Shared with
/// the SSAO temporal pass: history is rejected when the reprojected and stored
/// previous world positions disagree by more than this. 10% comfortably accepts
/// sub-pixel reprojection error while rejecting genuine depth discontinuities.
pub(crate) use crate::ssao_temporal::DISOCCLUSION_TOLERANCE;

/// Mutable interior of [`SsrTemporalState`].
struct SsrTemporalInner {
    /// Previous frame's resolved reflection colour, full-resolution
    /// `Rgba16Float` (RGB = reflected colour, A = confidence/fade).
    ssr_history: Option<Texture>,
    /// Previous frame's linear depth, full-resolution `R32Float`.
    prev_depth: Option<Texture>,
    /// Previous frame's `view * projection` matrix.
    prev_view_proj: Mat4,
    /// Whether `ssr_history`/`prev_depth`/`prev_view_proj` hold a valid prior
    /// frame at the recorded `(width, height)`.
    has_history: bool,
    /// Full-resolution dimensions the persistent textures were allocated for.
    /// A viewport-size change invalidates history (see [`Self::ensure_size`]).
    width: u32,
    height: u32,
}

impl SsrTemporalInner {
    fn new() -> Self {
        Self {
            ssr_history: None,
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

/// The SSR temporal-accumulation state of one camera view, which the view's
/// [`ViewState`](acacia_render::ViewState) holds for as long as it renders.
pub struct SsrTemporalState {
    inner: Mutex<SsrTemporalInner>,
}

impl Default for SsrTemporalState {
    fn default() -> Self {
        Self::new()
    }
}

impl SsrTemporalState {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(SsrTemporalInner::new()),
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
        let inner = self.inner.lock().expect("ssr temporal state poisoned");
        TemporalBuildState {
            has_history: inner.has_history,
            width: inner.width,
            height: inner.height,
        }
    }

    /// Ensure the persistent textures exist at the requested full-resolution
    /// size, reallocating (and invalidating history) on a size change. Returns
    /// clones of the `ssr_history` (`Rgba16Float`) and `prev_depth` (`R32Float`)
    /// textures for binding this frame; both are full-resolution.
    ///
    /// Allocation happens here rather than at build time because only the pass
    /// execution context exposes the GPU device.
    pub(crate) fn ensure_size(
        &self,
        gpu: &GpuDevice,
        full_width: u32,
        full_height: u32,
    ) -> Result<(Texture, Texture), GpuError> {
        let mut inner = self.inner.lock().expect("ssr temporal state poisoned");

        let size_changed = inner.width != full_width || inner.height != full_height;
        if size_changed || inner.ssr_history.is_none() || inner.prev_depth.is_none() {
            inner.ssr_history = Some(create_rgba16f(gpu, "ssr_history", full_width, full_height)?);
            inner.prev_depth = Some(create_r32(gpu, "ssr_prev_depth", full_width, full_height)?);
            inner.width = full_width;
            inner.height = full_height;
            // Freshly (re)allocated textures contain no valid prior frame.
            inner.has_history = false;
        }

        Ok((
            inner
                .ssr_history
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
        let mut inner = self.inner.lock().expect("ssr temporal state poisoned");
        inner.prev_view_proj = view_proj;
        inner.has_history = true;
    }

    /// Previous frame's `view * projection`, for the temporal uniform.
    pub(crate) fn prev_view_proj(&self) -> Mat4 {
        self.inner
            .lock()
            .expect("ssr temporal state poisoned")
            .prev_view_proj
    }

    /// A clone of the persistent `ssr_history` texture (the most recently
    /// resolved reflection colour that the composite consumed, full-resolution
    /// `Rgba16Float`), or `None` if no frame has been populated yet.
    ///
    /// The history copy is a verbatim copy of the resolved SSR result, so this
    /// is the exact signal the composite blended — the data multi-frame tests
    /// inspect to verify accumulation, blending, and disocclusion rejection.
    /// The returned [`Texture`] is created with `COPY_SRC`, so callers can
    /// copy it to a staging buffer for readback.
    pub fn history_texture(&self) -> Option<Texture> {
        self.inner
            .lock()
            .expect("ssr temporal state poisoned")
            .ssr_history
            .clone()
    }

    /// Mark the state as holding a history at `width` x `height`, as after a
    /// frame rendered at that size, without a GPU to allocate it on.
    #[cfg(test)]
    pub(crate) fn seed_history(&self, width: u32, height: u32) {
        let mut inner = self.inner.lock().expect("ssr temporal state poisoned");
        inner.width = width;
        inner.height = height;
        inner.has_history = true;
    }
}

fn create_rgba16f(
    gpu: &GpuDevice,
    label: &str,
    width: u32,
    height: u32,
) -> Result<Texture, GpuError> {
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
        format: TextureFormat::Rgba16Float,
        // Sampled by the temporal-resolve pass and written by the
        // history-population copy dispatch; COPY_DST lets tests seed it and
        // COPY_SRC lets them read it back.
        usage: TextureUsages::TEXTURE_BINDING
            | TextureUsages::STORAGE_BINDING
            | TextureUsages::COPY_DST
            | TextureUsages::COPY_SRC,
        view_formats: &[],
    })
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
        usage: TextureUsages::TEXTURE_BINDING
            | TextureUsages::STORAGE_BINDING
            | TextureUsages::COPY_DST
            | TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

#[cfg(test)]
#[path = "tests/ssr_temporal/mod.rs"]
mod tests;
