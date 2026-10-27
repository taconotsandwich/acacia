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

use std::sync::{
    atomic::{AtomicU32, Ordering},
    Arc, Mutex,
};

use acacia_ecs::World;
use acacia_gpu::api::{Texture, TextureDescriptor};
use acacia_gpu::TextureHandle;
use acacia_gpu::{Extent3d, GpuDevice, GpuError, TextureDimension, TextureFormat, TextureUsages};
use acacia_render::camera::CurrentRenderCameraOutput;
use acacia_render::{CurrentRenderView, CurrentViewHistory, RenderGraph};
use acacia_render3d::render_camera3d;
use glam::Mat4;

/// Disocclusion rejection tolerance for the SSR temporal resolve, expressed as
/// a fraction of the reprojected point's distance from the camera. Shared with
/// the SSAO temporal pass: history is rejected when the reprojected and stored
/// previous world positions disagree by more than this. 10% comfortably accepts
/// sub-pixel reprojection error while rejecting genuine depth discontinuities.
pub(crate) use crate::ssao_temporal::DISOCCLUSION_TOLERANCE;

/// The canonical callbacks whose encoded output SSR depends on.
#[derive(Clone, Copy, Debug)]
#[repr(u32)]
pub enum SsrProducer {
    DepthCopy = 1,
    GBuffer = 2,
    DepthNormal = 4,
    DeferredLighting = 8,
    ForwardOpaquePbr = 16,
    OpaqueUnlit = 32,
    Subsurface = 64,
}

const INPUTS: u32 = 1 | 2 | 4;
pub(crate) const HIZ_ENCODED: u32 = 1 << 16;
pub(crate) const TRACE_ENCODED: u32 = 1 << 17;
pub(crate) const RESOLVE_ENCODED: u32 = 1 << 18;
pub(crate) const HISTORY_ENCODED: u32 = 1 << 19;
const SSR_STAGES: u32 = HIZ_ENCODED | TRACE_ENCODED | RESOLVE_ENCODED | HISTORY_ENCODED;

/// The canonical camera admitted for one already prepared output.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SsrCamera {
    pub(crate) proj: Mat4,
    pub(crate) inv_proj: Mat4,
    pub(crate) view: Mat4,
    pub(crate) inv_view: Mat4,
}

impl SsrCamera {
    fn of(world: &World, prepared: &CurrentRenderView) -> Option<Self> {
        let (_, camera, transform) = render_camera3d(world)?;
        let projection = camera.projection_matrix();
        let view = camera.view_matrix(&transform);
        // This is the identical unjittered construction used by the canonical
        // 3D output provider. Never accept a different pose via scaled epsilon.
        if prepared.space != acacia_render::RenderViewSpace::World3D
            || projection * view != prepared.unjittered_view_projection
            || prepared.jitter_projection(prepared.unjittered_view_projection)
                != prepared.view_projection
        {
            return None;
        }
        // Trace coordinates use jitter(P) and V. The actual published VP is
        // jitter(P*V); do not require bitwise associativity between those forms.
        let proj = prepared.jitter_projection(projection);
        if ![proj, view, prepared.view_projection].iter().all(|matrix| {
            let determinant = matrix.determinant();
            matrix.is_finite() && determinant.is_finite() && determinant != 0.0
        }) {
            return None;
        }
        let inv_proj = proj.inverse();
        let inv_view = view.inverse();
        if !inv_proj.is_finite()
            || !inv_view.is_finite()
            || !prepared.view_projection.inverse().is_finite()
        {
            return None;
        }
        Some(Self {
            proj,
            inv_proj,
            view,
            inv_view,
        })
    }
}

/// One output's immutable identity and completion marks. Every callback captures
/// this attempt before recording; a later output cannot redirect its marks.
#[derive(Debug)]
pub struct SsrAttempt {
    pub(crate) frame: u64,
    pub(crate) pre_exposure: f32,
    pub(crate) view_proj: Mat4,
    pub(crate) camera: Option<SsrCamera>,
    required: AtomicU32,
    encoded: AtomicU32,
    result: Mutex<Option<TextureHandle>>,
}

impl SsrAttempt {
    pub fn producer_encoded(&self, producer: SsrProducer) {
        self.mark_encoded(producer as u32);
    }

    pub(crate) fn require_stages(&self, stages: u32) {
        self.required.fetch_or(stages, Ordering::Relaxed);
    }

    pub(crate) fn mark_encoded(&self, stages: u32) {
        self.encoded.fetch_or(stages, Ordering::Release);
    }

    pub(crate) fn inputs_ready(&self) -> bool {
        let required = self.required.load(Ordering::Relaxed) & INPUTS;
        required & SsrProducer::DepthCopy as u32 != 0
            && required & (SsrProducer::GBuffer as u32 | SsrProducer::DepthNormal as u32) != 0
            && self.encoded.load(Ordering::Acquire) & required == required
    }

    pub(crate) fn stages_ready(&self, stages: u32) -> bool {
        self.inputs_ready() && self.encoded.load(Ordering::Acquire) & stages == stages
    }

    pub(crate) fn record_result(&self, handle: TextureHandle) {
        *self.result.lock().expect("SSR attempt poisoned") = Some(handle);
        self.mark_encoded(HISTORY_ENCODED);
    }

    /// Whether this exact texture contains this output's successfully encoded
    /// SSR result. Missing/error paths bind confidence zero instead.
    pub fn result_ready(&self, handle: TextureHandle) -> bool {
        let required = self.required.load(Ordering::Relaxed) & SSR_STAGES;
        required & (HIZ_ENCODED | TRACE_ENCODED | HISTORY_ENCODED)
            == HIZ_ENCODED | TRACE_ENCODED | HISTORY_ENCODED
            && self.stages_ready(required)
            && *self.result.lock().expect("SSR attempt poisoned") == Some(handle)
    }

    pub(crate) fn source_ready(&self) -> bool {
        let required = self.required.load(Ordering::Relaxed);
        required & !INPUTS & !SSR_STAGES != 0
            && self.inputs_ready()
            && self.encoded.load(Ordering::Acquire) & required == required
            && self.pre_exposure.is_finite()
            && self.pre_exposure > 0.0
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct SsrSourceFrame {
    pub(crate) frame: u64,
    pub(crate) handle: TextureHandle,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) pre_exposure: f32,
    pub(crate) view_proj: Mat4,
}

/// Begin the selected output before any graph feature captures its callbacks.
/// Registered through the existing SSR-filtered RenderOutputPreparers owner.
pub fn prepare_ssr_output(world: &mut World) {
    let (state, frame, pre_exposure, view_proj, camera) = {
        let (Some(history), Some(view)) = (
            world.get_resource::<CurrentViewHistory>(),
            world.get_resource::<CurrentRenderView>(),
        ) else {
            return;
        };
        let pre_exposure = world
            .get_resource::<CurrentRenderCameraOutput>()
            .map_or(1.0, |output| output.pre_exposure);
        (
            history.state().get_or_default::<SsrTemporalState>(),
            history.frame_index(),
            pre_exposure,
            view.view_projection,
            SsrCamera::of(world, &view),
        )
    };
    // The shared specular evaluator needs the same BRDF lookup even when no
    // sky or probe has created it. An unavailable prerequisite admits no SSR.
    let camera = camera.filter(|_| ensure_brdf_lut(world));
    let mut inner = state.inner.lock().expect("ssr temporal state poisoned");
    inner.attempt = Some(Arc::new(SsrAttempt {
        frame,
        pre_exposure,
        view_proj,
        camera,
        required: AtomicU32::new(0),
        encoded: AtomicU32::new(0),
        result: Mutex::new(None),
    }));
}

fn ensure_brdf_lut(world: &mut World) -> bool {
    if world.get_resource::<acacia_light3d::IblBrdfLut>().is_some() {
        return true;
    }
    let (Some(gpu), Some(shaders)) = (
        world.get_resource::<GpuDevice>().map(|gpu| gpu.clone()),
        world
            .get_resource::<acacia_shader::ShaderVariantCache>()
            .map(|cache| cache.library().clone()),
    ) else {
        return false;
    };
    match acacia_light3d::IblBrdfLut::new(&gpu, &shaders) {
        Ok(lookup) => {
            world.insert_resource(lookup);
            true
        }
        Err(error) => {
            tracing::warn!("SSR BRDF lookup preparation failed: {error}");
            false
        }
    }
}

/// Mutable interior of [`SsrTemporalState`].
struct SsrTemporalInner {
    attempt: Option<Arc<SsrAttempt>>,
    source: Option<SsrSourceFrame>,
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
            attempt: None,
            source: None,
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
        let resolves = history.is_valid()
            && bs.has_history
            && bs.width == width
            && bs.height == height
            && state.source_frame(&history, width, height).is_some();
        (Some(state), resolves)
    }

    /// Capture the already prepared attempt of this output. A disabled feature
    /// or a graph outside the canonical output path has no admissible attempt.
    pub fn attempt(world: &World, graph: &RenderGraph) -> Option<Arc<SsrAttempt>> {
        if !graph.schedules_feature("acacia::ssr") {
            return None;
        }
        let history = world.get_resource::<CurrentViewHistory>()?;
        let state = history.state().get::<Self>()?;
        let inner = state.inner.lock().expect("ssr temporal state poisoned");
        inner
            .attempt
            .as_ref()
            .filter(|attempt| attempt.frame == history.frame_index())
            .cloned()
    }

    /// Register one actually scheduled producer and capture its output-scoped
    /// attempt. Registration is not a success mark.
    pub fn producer_attempt(
        world: &World,
        graph: &RenderGraph,
        producer: SsrProducer,
    ) -> Option<Arc<SsrAttempt>> {
        let attempt = Self::attempt(world, graph)?;
        attempt.require_stages(producer as u32);
        Some(attempt)
    }

    pub(crate) fn source_frame(
        &self,
        history: &CurrentViewHistory,
        width: u32,
        height: u32,
    ) -> Option<SsrSourceFrame> {
        let inner = self.inner.lock().expect("ssr temporal state poisoned");
        let source = inner.source?;
        (history.is_valid()
            && source.frame.checked_add(1) == Some(history.frame_index())
            && source.width == width
            && source.height == height
            && history.texture("ssr_scene_color") == Some(source.handle)
            && source.pre_exposure.is_finite()
            && source.pre_exposure > 0.0)
            .then_some(source)
    }

    pub(crate) fn record_source(
        &self,
        attempt: &Arc<SsrAttempt>,
        handle: TextureHandle,
        width: u32,
        height: u32,
    ) {
        if !attempt.source_ready() {
            return;
        }
        let mut inner = self.inner.lock().expect("ssr temporal state poisoned");
        if !inner
            .attempt
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, attempt))
        {
            return;
        }
        inner.source = Some(SsrSourceFrame {
            frame: attempt.frame,
            handle,
            width,
            height,
            pre_exposure: attempt.pre_exposure,
            view_proj: attempt.view_proj,
        });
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

    pub(crate) fn previous_depth_texture(&self) -> Option<Texture> {
        self.inner
            .lock()
            .expect("ssr temporal state poisoned")
            .prev_depth
            .clone()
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
