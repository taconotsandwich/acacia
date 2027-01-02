mod diagnostics;
mod quality;
mod warmup;
pub(crate) use diagnostics::{BadRendererReason, prune_reported_bad_renderers};
use std::collections::HashMap;
use std::sync::Arc;
pub use warmup::{CurrentPipelineWarmTarget, PipelineWarmPass};

use acacia_core::{AssetId, Entity};
use acacia_ecs::{Resource, World};
use acacia_loader::RendererManifest;

use crate::camera_source::CameraSourceKind;
use crate::config::{AcaciaRendererConfig, RenderConfigError};
use crate::culling::{CullingParams, CullingResults, KindCuller, culling_results_from_visible};
use crate::driver::KindCameras;
use crate::feature::{
    AcaciaRenderFeature, AcaciaRenderFeatureInfo, NativeRenderFeature, PipelineSlot, RenderPassEvent, RenderingPath,
    ScriptFeatureAdapter,
};
use crate::graph::RhiRenderGraph;
use crate::render_graph::{RenderGraph, RenderGraphContext};

/// Vertex buffer layout for a unit quad carrying `Float32x2` position at
/// location 0 and `Float32x2` UV at location 1.
pub fn unit_quad_vertex_buffer_layout(array_stride: u64) -> acacia_rhi::VertexBufferLayout {
    const ATTRS: &[acacia_rhi::VertexAttribute] = &[
        acacia_rhi::VertexAttribute {
            format: acacia_rhi::VertexFormat::Float32x2,
            offset: 0,
            shader_location: 0,
        },
        acacia_rhi::VertexAttribute {
            format: acacia_rhi::VertexFormat::Float32x2,
            offset: 8,
            shader_location: 1,
        },
    ];
    acacia_rhi::VertexBufferLayout::new(array_stride, acacia_rhi::VertexStepMode::Vertex, ATTRS.to_vec())
}

/// Validation error when a feature's dependencies are not satisfied.
#[derive(Debug, thiserror::Error)]
pub enum PipelineValidationError {
    #[error("Render pipeline contains a feature with an empty ID")]
    EmptyFeatureId,
    #[error("Render pipeline contains duplicate feature ID \"{feature_id}\"")]
    DuplicateFeatureId { feature_id: &'static str },
    #[error("Feature \"{feature_id}\" requires {missing} but no earlier feature produces it")]
    UnsatisfiedRequirement {
        feature_id: &'static str,
        missing: PipelineSlot,
    },
}

/// A feature is shared, not copied, between a pipeline and its clones, so a
/// camera renderer composed from the plugin baseline keeps the plugin
/// instances it does not reconfigure. Its event and order are the feature's
/// own unless an authored renderer set others.
#[derive(Clone)]
pub(crate) struct FeatureEntry {
    pub(crate) feature: Arc<dyn NativeRenderFeature>,
    enabled: bool,
    pub(crate) event: Option<RenderPassEvent>,
    pub(crate) order: i32,
    pub(crate) settings: acacia_binary::Table,
}

impl FeatureEntry {
    pub(crate) fn new(feature: Box<dyn NativeRenderFeature>, enabled: bool) -> Self {
        Self::from_arc(feature.into(), enabled)
    }

    pub(crate) fn from_arc(feature: Arc<dyn NativeRenderFeature>, enabled: bool) -> Self {
        Self {
            event: feature.event(),
            order: feature.order(),
            feature,
            enabled,
            settings: acacia_binary::Table::new(),
        }
    }

    pub(crate) fn id(&self) -> &'static str {
        self.feature.id()
    }

    pub(crate) fn enabled(&self) -> bool {
        self.enabled
    }

    /// Where the entry draws among the entries with an event: by event, then
    /// order, then id. `None` for an entry with no event.
    fn key(&self) -> Option<(RenderPassEvent, i32, &'static str)> {
        self.event.map(|event| (event, self.order, self.id()))
    }
}

/// Ordered list of rendering features. ECS Resource.
#[derive(Clone)]
pub struct AcaciaRenderer {
    features: Vec<FeatureEntry>,
    /// The rendering path the pipeline is shaped for, if any.
    path: Option<RenderingPath>,
}

impl std::fmt::Debug for AcaciaRenderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AcaciaRenderer")
            .field("feature_count", &self.features.len())
            .finish()
    }
}

impl Resource for AcaciaRenderer {}

impl acacia_core::Asset for AcaciaRenderer {
    const TYPE_NAME: &'static str = "acacia.render.renderer";
}

/// What the features of an output that draw once per frame draw over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OncePerFrameCover {
    /// The output's view, which the frame composites into its viewport.
    View,
    /// The whole frame target, which they draw into themselves.
    FrameTarget,
}

impl AcaciaRenderer {
    pub fn new() -> Self {
        Self {
            features: Vec::new(),
            path: None,
        }
    }

    /// Add a native engine feature where it draws: at its
    /// [event](AcaciaRenderFeature::event) and
    /// [order](AcaciaRenderFeature::order) among the features already here.
    pub fn add_feature(&mut self, feature: Box<dyn NativeRenderFeature>) {
        self.add_feature_enabled(feature, true);
    }

    /// [`AcaciaRenderer::add_feature`] with an explicit enabled state.
    pub fn add_feature_enabled(&mut self, feature: Box<dyn NativeRenderFeature>, enabled: bool) {
        self.place(FeatureEntry::new(feature, enabled));
    }

    /// Add a script [`AcaciaRenderFeature`] using default engine metadata.
    pub fn add_script_feature<F: AcaciaRenderFeature>(&mut self, feature: F) {
        self.add_feature(Box::new(ScriptFeatureAdapter(feature)));
    }

    /// Put `entry` with an event before the first feature that draws after
    /// it, so the features with an event stay in `(event, order, id)` order,
    /// and `entry` without one after every feature already here.
    pub(crate) fn place(&mut self, entry: FeatureEntry) {
        let index = entry
            .key()
            .and_then(|key| {
                self.features
                    .iter()
                    .position(|placed| placed.key().is_some_and(|placed| placed > key))
            })
            .unwrap_or(self.features.len());
        self.features.insert(index, entry);
    }

    /// The features, in order, each with its enabled state.
    pub(crate) fn into_entries(self) -> Vec<FeatureEntry> {
        self.features
    }

    /// Remove the feature `id` and return its entry.
    pub(crate) fn take(&mut self, id: &str) -> Option<FeatureEntry> {
        let index = self.feature_index(id)?;
        Some(self.features.remove(index))
    }

    /// Borrow the entry for feature `id`, if present.
    pub(crate) fn entry(&self, id: &str) -> Option<&FeatureEntry> {
        self.features.iter().find(|entry| entry.id() == id)
    }

    /// Replace the entry at `entry.id()` in place, preserving its slot in the
    /// feature list. Returns the previous entry if found.
    pub(crate) fn replace_entry(&mut self, entry: FeatureEntry) -> Option<FeatureEntry> {
        let index = self.feature_index(entry.id())?;
        Some(std::mem::replace(&mut self.features[index], entry))
    }

    /// Restore an entry at `index`, clamped to the current length.
    pub(crate) fn insert_at(&mut self, index: usize, entry: FeatureEntry) {
        let index = index.min(self.features.len());
        self.features.insert(index, entry);
    }

    /// Remove a feature by its stable ID. Returns true if found and removed.
    pub fn remove_feature(&mut self, id: &str) -> bool {
        self.take(id).is_some()
    }

    /// Toggle a feature on or off at runtime without removing it. A shaped
    /// pipeline draws it as its path says, whatever its state (see
    /// [`AcaciaRenderer::shape_for`]). Returns true when a matching feature
    /// was found.
    pub fn set_feature_enabled(&mut self, id: &str, enabled: bool) -> bool {
        if let Some(entry) = self.features.iter_mut().find(|e| e.feature.id() == id) {
            entry.enabled = enabled;
            true
        } else {
            false
        }
    }

    /// Shape this pipeline for `path`, or for no path. A pipeline shaped for
    /// a path draws none of the features that do not draw on it, and every
    /// feature it cannot draw without, enabled or not; it draws the others
    /// when they are enabled. Shaping keeps each feature's enabled state, so
    /// what the pipeline draws follows from those states and `path` alone,
    /// whatever it was shaped for before. Returns the ids of the enabled
    /// features `path` draws without.
    pub fn shape_for(&mut self, path: Option<RenderingPath>) -> Vec<&'static str> {
        self.path = path;
        self.features
            .iter()
            .filter(|entry| entry.enabled && !self.shaped_draws(entry))
            .map(|entry| entry.feature.id())
            .collect()
    }

    /// Whether the pipeline, as shaped, draws with `entry`, leaving aside
    /// whether a later feature asks for one [drawn on
    /// demand](AcaciaRenderFeature::drawn_on_demand).
    fn shaped_draws(&self, entry: &FeatureEntry) -> bool {
        let Some(path) = self.path else {
            return entry.enabled;
        };
        entry.feature.rendering_paths().contains(path) && (entry.enabled || entry.feature.required_by().contains(path))
    }

    /// Whether the pipeline, as shaped, draws with each of its features, in
    /// order.
    fn drawn(&self) -> Vec<bool> {
        let shaped: Vec<bool> = self.features.iter().map(|entry| self.shaped_draws(entry)).collect();
        // The features that ask for those drawn on demand, which ask
        // nothing of each other.
        let asks: Vec<bool> = self
            .features
            .iter()
            .zip(&shaped)
            .map(|(entry, &shaped)| shaped && !entry.feature.drawn_on_demand() && entry.feature.is_active())
            .collect();
        self.features
            .iter()
            .enumerate()
            .map(|(index, entry)| shaped[index] && (!entry.feature.drawn_on_demand() || self.asked(index, &asks)))
            .collect()
    }

    /// Whether a feature that `asks` after the one at `index` requires a
    /// slot that one produces and no feature that asks before it produces.
    fn asked(&self, index: usize, asks: &[bool]) -> bool {
        let offered = self.features[index].feature.produces();
        let mut made: Vec<PipelineSlot> = Vec::new();
        for (later, entry) in self.features.iter().enumerate() {
            if !asks[later] {
                continue;
            }
            if later > index
                && entry
                    .feature
                    .requires()
                    .iter()
                    .any(|slot| offered.contains(slot) && !made.contains(slot))
            {
                return true;
            }
            made.extend(entry.feature.produces());
        }
        false
    }

    /// Check feature dependencies against the standard imported frame target
    /// and the outputs of earlier features.
    pub fn validate(&self) -> Result<(), Vec<PipelineValidationError>> {
        self.validate_for_output(crate::FRAME_TARGET_GRAPH_OUTPUT)
    }

    /// Validate against the actual color target imported by the frame driver.
    pub fn validate_for_output(&self, output: &str) -> Result<(), Vec<PipelineValidationError>> {
        let mut available = vec![
            PipelineSlot::Buffer("light_buffer".into()),
            PipelineSlot::Color(output.into()),
        ];
        let mut errors = self.id_errors();

        for (entry, drawn) in self.features.iter().zip(self.drawn()) {
            let feature_id = entry.feature.id();
            if !drawn || !entry.feature.is_active() {
                continue;
            }

            for req in entry.feature.requires() {
                if !available.contains(&req) {
                    errors.push(PipelineValidationError::UnsatisfiedRequirement {
                        feature_id,
                        missing: req,
                    });
                }
            }

            available.extend(entry.feature.produces());
        }

        if errors.is_empty() { Ok(()) } else { Err(errors) }
    }

    /// Iterate active features and call build() on each.
    pub fn build_graph(&self, graph: &mut RhiRenderGraph, world: &World) {
        self.build_output_graph(graph, world, true, false);
    }

    /// Build the graph of one output of a frame: every active feature, and
    /// those that draw once per frame only when `once_per_frame`.
    pub(crate) fn build_output_graph(
        &self,
        graph: &mut RhiRenderGraph,
        world: &World,
        once_per_frame: bool,
        capture: bool,
    ) {
        self.build_output_graph_observed(graph, world, once_per_frame, capture, |_, _, _| {});
    }

    pub(crate) fn build_output_graph_observed(
        &self,
        graph: &mut RhiRenderGraph,
        world: &World,
        once_per_frame: bool,
        capture: bool,
        mut observe: impl FnMut(&FeatureEntry, Option<crate::resource::VirtualResourceId>, std::ops::Range<usize>),
    ) {
        let mut available = vec![PipelineSlot::Buffer("light_buffer".into())];
        if let Some(id) = graph.output {
            available.push(PipelineSlot::Color(graph.resources[id.0 as usize].name.clone()));
        }
        let mut scheduled = Vec::new();
        for entry in self.active_features() {
            if capture
                && (!entry.feature.in_capture()
                    || entry.feature.requires().iter().any(|slot| !available.contains(slot)))
            {
                continue;
            }
            if entry.feature.draws_in_output(world) && (once_per_frame || !entry.feature.draws_once_per_frame()) {
                scheduled.push(entry);
                available.extend(entry.feature.produces());
            }
        }
        graph.scheduled_features = scheduled.iter().map(|entry| entry.id()).collect();
        let owned_rhi = std::mem::replace(graph, RhiRenderGraph::new(1, 1));
        let mut script_graph = RenderGraph::from_rhi(owned_rhi, Some(world));
        let ctx = RenderGraphContext::for_output(&script_graph.rhi, world);
        for entry in scheduled {
            let scene = script_graph.rhi.resource_id(script_graph.rhi.scene_color());
            let start = script_graph.rhi.passes.len();
            entry.feature.add_passes(&mut script_graph, &ctx);
            observe(entry, scene, start..script_graph.rhi.passes.len());
        }
        *graph = script_graph.into_rhi();
    }

    /// What the active features that draw once per frame draw over, if there
    /// are any: the whole frame target when each draws into it, else the
    /// output's view.
    pub(crate) fn once_per_frame_cover(&self) -> Option<OncePerFrameCover> {
        let frame_target = PipelineSlot::Color(crate::FRAME_TARGET_GRAPH_OUTPUT.into());
        let mut features = self
            .active_features()
            .filter(|entry| entry.feature.draws_once_per_frame())
            .peekable();
        features.peek()?;
        Some(
            if features.all(|entry| entry.feature.produces().contains(&frame_target)) {
                OncePerFrameCover::FrameTarget
            } else {
                OncePerFrameCover::View
            },
        )
    }

    /// Whether an active feature resolves over frames from a jittered
    /// projection, so the views drawn with this pipeline jitter.
    pub(crate) fn jitters(&self, world: &World) -> bool {
        self.active_features()
            .any(|entry| entry.feature.jitter() && entry.feature.draws_in_output(world))
    }

    /// Whether an active feature that draws in the current output samples
    /// its motion.
    pub(crate) fn reads_motion(&self, world: &World) -> bool {
        self.active_features()
            .any(|entry| entry.feature.reads_motion() && entry.feature.draws_in_output(world))
    }

    /// Add the frame passes of each active feature whose id is not in
    /// `built`, and add its id there.
    pub(crate) fn build_frame_graph(&self, graph: &mut RhiRenderGraph, world: &World, built: &mut Vec<&'static str>) {
        let owned_rhi = std::mem::replace(graph, RhiRenderGraph::frame_scoped(1, 1));
        let mut script_graph = RenderGraph::from_rhi(owned_rhi, Some(world));
        let ctx = RenderGraphContext::for_frame(&script_graph.rhi, world);
        for entry in self.active_features() {
            let id = entry.feature.id();
            if !built.contains(&id) {
                built.push(id);
                entry.feature.add_frame_passes(&mut script_graph, &ctx);
            }
        }
        *graph = script_graph.into_rhi();
    }
    pub(crate) fn schedules_frame_feature(&self, id: &str) -> bool {
        self.active_features().any(|entry| entry.feature.id() == id)
    }

    fn active_features(&self) -> impl Iterator<Item = &FeatureEntry> {
        self.features
            .iter()
            .zip(self.drawn())
            .filter(|(entry, drawn)| *drawn && entry.feature.is_active())
            .map(|(entry, _)| entry)
    }

    /// Returns read-only metadata about all features for the editor UI.
    pub fn feature_info(&self) -> Vec<AcaciaRenderFeatureInfo> {
        self.features
            .iter()
            .zip(self.drawn())
            .map(|(entry, drawn)| AcaciaRenderFeatureInfo {
                id: entry.feature.id(),
                name: entry.feature.name().to_string(),
                description: entry.feature.description().to_string(),
                enabled: drawn,
                requires: entry.feature.requires(),
                produces: entry.feature.produces(),
                event: entry.event,
                order: entry.order,
            })
            .collect()
    }

    pub(crate) fn draws_feature(&self, id: &str, world: &World) -> bool {
        self.active_features()
            .any(|entry| entry.id() == id && entry.feature.draws_in_output(world))
    }

    pub fn has_feature(&self, id: &str) -> bool {
        self.features.iter().any(|entry| entry.feature.id() == id)
    }

    /// Whether the shaped pipeline draws a feature that clusters lights.
    pub(crate) fn has_light_clusters(&self) -> bool {
        self.features
            .iter()
            .zip(self.drawn())
            .any(|(entry, drawn)| drawn && entry.feature.clusters_lights())
    }

    pub fn feature_index(&self, id: &str) -> Option<usize> {
        self.features.iter().position(|entry| entry.feature.id() == id)
    }

    /// Number of features in the pipeline.
    pub fn feature_count(&self) -> usize {
        self.features.len()
    }

    /// An error for each feature with an empty id or the id of a feature
    /// before it.
    pub(crate) fn id_errors(&self) -> Vec<PipelineValidationError> {
        let mut seen_ids: Vec<&'static str> = Vec::new();
        let mut errors = Vec::new();
        for entry in &self.features {
            let feature_id = entry.feature.id();
            if feature_id.is_empty() {
                errors.push(PipelineValidationError::EmptyFeatureId);
            } else if seen_ids.contains(&feature_id) {
                errors.push(PipelineValidationError::DuplicateFeatureId { feature_id });
            } else {
                seen_ids.push(feature_id);
            }
        }
        errors
    }

    /// Remove every feature not [supported](AcaciaRenderFeature::supported_on)
    /// on a device with `capabilities`, and return their ids.
    pub(crate) fn drop_unsupported(&mut self, capabilities: &acacia_rhi::GraphicsCapabilities) -> Vec<&'static str> {
        let mut dropped = Vec::new();
        self.features.retain(|entry| {
            let supported = entry.feature.supported_on(capabilities);
            if !supported {
                dropped.push(entry.id());
            }
            supported
        });
        dropped
    }
}

impl Default for AcaciaRenderer {
    fn default() -> Self {
        Self::new()
    }
}

type KindRendererInitializer = fn(&mut AcaciaRenderer);

type KindRendererSettings = fn(&mut World, &AcaciaRendererConfig);

type PipelineBaselineHook = fn(&mut AcaciaRenderer);

/// The renderers [`assemble_renderers`](crate::config::assemble_renderers)
/// composes from: the live renderer and each kind's renderer as the plugins
/// registered them.
#[derive(Clone)]
pub(crate) struct AssemblyBaseline {
    pub(crate) live: Option<AcaciaRenderer>,
    pub(crate) kinds: HashMap<CameraSourceKind, AcaciaRenderer>,
}

/// A runtime override layered above renderer assembly and replayed on each
/// subsequent [`assemble_renderers`](crate::config::assemble_renderers) call.
#[derive(Clone)]
pub(crate) struct RendererOverrideEntry {
    pub(crate) kind: CameraSourceKind,
    pub(crate) renderer: Option<AssetId>,
    pub(crate) op: RendererOverride,
}

/// One runtime edit applied to a renderer after assembly.
#[derive(Clone)]
pub(crate) enum RendererOverride {
    SetFeatureEnabled {
        id: String,
        enabled: bool,
    },
    SetFeatureSetting {
        id: String,
        key: String,
        value: acacia_binary::Value,
    },
    InsertFeature {
        id: String,
        enabled: bool,
        event: Option<RenderPassEvent>,
        order: Option<i32>,
        settings: acacia_binary::Table,
    },
    RemoveFeature {
        id: String,
    },
    MoveFeature {
        id: String,
        event: Option<RenderPassEvent>,
        order: i32,
    },
}

pub(crate) type PostAssemblyFn = Arc<dyn Fn(&mut AcaciaRenderer) + Send + Sync>;

/// A keyed post-assembly edit applied to a camera kind's default renderer.
pub(crate) struct PostAssemblyEdit {
    pub(crate) kind: CameraSourceKind,
    pub(crate) key: &'static str,
    pub(crate) apply: PostAssemblyFn,
}

/// Every baked renderer a camera may name, other than the ones merged into
/// the live [`AcaciaRenderer`] or a kind's renderer, every camera kind that
/// cannot draw through the live renderer, and the cameras of every kind a
/// frame renders. A camera whose renderer is not here draws with its kind's,
/// else with the live renderer, so script edits to the default renderer reach
/// it. ECS Resource.
#[derive(Default)]
pub struct CameraRenderers {
    renderers: HashMap<AssetId, AcaciaRenderer>,
    renderer_kinds: HashMap<AssetId, CameraSourceKind>,
    pub(crate) reported_bad_renderers: HashMap<Option<Entity>, (AssetId, BadRendererReason)>,
    kinds: HashMap<CameraSourceKind, AcaciaRenderer>,
    initializers: HashMap<CameraSourceKind, Vec<KindRendererInitializer>>,
    baseline_hooks: Vec<PipelineBaselineHook>,
    settings: HashMap<CameraSourceKind, Vec<KindRendererSettings>>,
    defaults: HashMap<CameraSourceKind, AssetId>,
    cameras: HashMap<CameraSourceKind, KindCameras>,
    cullers: HashMap<CameraSourceKind, KindCuller>,
    baseline: Option<AssemblyBaseline>,
    live_kind: Option<CameraSourceKind>,
    overrides: Vec<RendererOverrideEntry>,
    post_assembly: Vec<PostAssemblyEdit>,
    quality: QualitySelection,
}

impl Resource for CameraRenderers {}

/// The quality level the renderers were assembled at, and the one set for
/// them.
#[derive(Default)]
struct QualitySelection {
    /// What the renderers were last assembled from, which a switch of level
    /// assembles again.
    manifest: Option<RendererManifest>,
    /// The level the renderers draw at; `None` with the render pipeline
    /// settings' own.
    assembled: Option<usize>,
    /// The level set for the renderers; `None` while automatic selection
    /// picks it.
    chosen: Option<usize>,
    /// The level that was set when the renderers last took one, which a
    /// different `chosen` switches from.
    applied: Option<usize>,
    /// The renderer a camera that names each key draws with at the
    /// assembled level.
    substitutions: HashMap<AssetId, AssetId>,
}

/// Log that `id` was registered after the renderers were assembled.
pub(crate) fn log_registered_after_assembly(id: String) {
    tracing::error!("{}", RenderConfigError::RegisteredAfterAssembly { id });
}

type PipelineHookSnapshot = Vec<(&'static str, bool, Option<RenderPassEvent>, i32, Vec<PipelineSlot>)>;

fn hook_snapshot(pipeline: &AcaciaRenderer) -> PipelineHookSnapshot {
    pipeline
        .feature_info()
        .into_iter()
        .map(|info| (info.id, info.enabled, info.event, info.order, info.produces))
        .collect()
}

/// Run `hooks` on `pipeline` until a full pass leaves feature ids, placement
/// and outputs unchanged (bounded by `hooks.len() + 1` passes), so mutually
/// dependent hooks converge regardless of registration order.
fn run_hooks_to_fixed_point(hooks: &[PipelineBaselineHook], pipeline: &mut AcaciaRenderer) {
    if hooks.is_empty() {
        return;
    }
    let max_passes = hooks.len() + 1;
    for _ in 0..max_passes {
        let before = hook_snapshot(pipeline);
        for hook in hooks {
            hook(pipeline);
        }
        if hook_snapshot(pipeline) == before {
            break;
        }
    }
}

fn apply_hooks_to_baseline(hooks: &[PipelineBaselineHook], baseline: &mut AssemblyBaseline) {
    if hooks.is_empty() {
        return;
    }
    if let Some(live) = &mut baseline.live {
        run_hooks_to_fixed_point(hooks, live);
    }
    let mut kinds: Vec<CameraSourceKind> = baseline.kinds.keys().copied().collect();
    kinds.sort_unstable();
    for kind in kinds {
        if let Some(pipeline) = baseline.kinds.get_mut(&kind) {
            run_hooks_to_fixed_point(hooks, pipeline);
        }
    }
}

impl CameraRenderers {
    pub fn set_default(&mut self, kind: CameraSourceKind, renderer: AssetId) {
        self.defaults.insert(kind, renderer);
        if renderer != AssetId::NIL {
            self.renderer_kinds.insert(renderer, kind);
        }
    }

    pub fn resolve(
        &self,
        renderer: Option<AssetId>,
        kind: Option<CameraSourceKind>,
    ) -> acacia_core::AssetReferenceResolution {
        let renderer = renderer.map(|renderer| self.substitute(renderer));
        let default = kind.and_then(|kind| self.defaults.get(&kind).copied());
        acacia_core::resolve_asset_reference(renderer, default, |id| {
            if let Some(expected) = kind
                && let Some(actual) = self.renderer_kinds.get(&id).copied()
                && actual != expected
            {
                return false;
            }
            self.renderers.contains_key(&id) || Some(id) == default
        })
    }

    pub fn insert(&mut self, renderer: AssetId, pipeline: AcaciaRenderer) {
        self.renderers.insert(renderer, pipeline);
    }

    pub fn insert_for_kind(&mut self, kind: CameraSourceKind, renderer: AssetId, pipeline: AcaciaRenderer) {
        self.renderers.insert(renderer, pipeline);
        self.renderer_kinds.insert(renderer, kind);
    }

    pub fn renderer_kind(&self, renderer: AssetId) -> Option<CameraSourceKind> {
        self.renderer_kinds.get(&renderer).copied()
    }

    pub fn renderer(&self, renderer: AssetId) -> Option<&AcaciaRenderer> {
        self.renderers.get(&renderer)
    }

    pub fn renderer_mut(&mut self, renderer: AssetId) -> Option<&mut AcaciaRenderer> {
        self.renderers.get_mut(&renderer)
    }

    /// Whether [`assemble_renderers`](crate::config::assemble_renderers) has
    /// assembled these renderers.
    pub fn is_assembled(&self) -> bool {
        self.baseline.is_some()
    }

    /// Record a post-assembly edit for `kind`'s default renderer under `key`,
    /// replacing any previous edit with the same `(kind, key)`. Subsequent
    /// calls to [`assemble_renderers`](crate::config::assemble_renderers)
    /// replay it after assembly and before runtime feature overrides.
    pub fn record_kind_post_assembly(
        &mut self,
        kind: CameraSourceKind,
        key: &'static str,
        apply: impl Fn(&mut AcaciaRenderer) + Send + Sync + 'static,
    ) {
        let edit = PostAssemblyEdit {
            kind,
            key,
            apply: Arc::new(apply),
        };
        if let Some(existing) = self
            .post_assembly
            .iter_mut()
            .find(|existing| existing.kind == kind && existing.key == key)
        {
            *existing = edit;
        } else {
            self.post_assembly.push(edit);
        }
    }

    pub(crate) fn post_assembly_edits(&self) -> Vec<(CameraSourceKind, PostAssemblyFn)> {
        self.post_assembly
            .iter()
            .map(|edit| (edit.kind, Arc::clone(&edit.apply)))
            .collect()
    }

    pub(crate) fn record_override(&mut self, entry: RendererOverrideEntry) {
        self.overrides.push(entry);
    }

    pub(crate) fn overrides(&self) -> Vec<RendererOverrideEntry> {
        self.overrides.clone()
    }

    pub(crate) fn default_renderer(&self, kind: CameraSourceKind) -> Option<AssetId> {
        self.defaults.get(&kind).copied()
    }

    pub(crate) fn substitute(&self, renderer: AssetId) -> AssetId {
        self.quality.substitutions.get(&renderer).copied().unwrap_or(renderer)
    }

    pub(crate) fn live_kind(&self) -> Option<CameraSourceKind> {
        self.live_kind
    }

    pub(crate) fn set_live_kind(&mut self, kind: Option<CameraSourceKind>) {
        self.live_kind = kind;
    }

    pub fn register_kind_initializer(&mut self, kind: CameraSourceKind, initialize: fn(&mut AcaciaRenderer)) {
        let initializers = self.initializers.entry(kind).or_default();
        let registered = !initializers
            .iter()
            .any(|&registered| std::ptr::fn_addr_eq(registered, initialize));
        if registered {
            initializers.push(initialize);
        }
        if self.kinds.contains_key(&kind) {
            let reconciled = self.baseline.is_some();
            if let Some(pipeline) = self.kinds.get_mut(&kind) {
                initialize(pipeline);
            }
            if reconciled && let Some(mut pipeline) = self.kinds.remove(&kind) {
                self.run_baseline_hooks_on(&mut pipeline);
                self.kinds.insert(kind, pipeline);
            }
        }
        if registered && self.baseline.is_some() {
            log_registered_after_assembly(format!("{kind:?}"));
            let hooks = self.baseline_hooks.clone();
            if let Some(pipeline) = self.baseline.as_mut().and_then(|b| b.kinds.get_mut(&kind)) {
                initialize(pipeline);
                run_hooks_to_fixed_point(&hooks, pipeline);
            }
        }
    }

    /// Register a baseline reconciliation hook called on the live renderer and
    /// each camera kind's renderer when building the assembly baseline, before
    /// baked renderers merge. Hooks let features whose target or placement
    /// depends on sibling features resolve against the full set of registered
    /// plugins regardless of plugin registration order.
    ///
    /// Registering the same hook twice is a no-op. Registering a hook after
    /// assembly logs [`RenderConfigError::RegisteredAfterAssembly`] and applies
    /// the hook to the stored baseline.
    pub fn register_baseline_hook(&mut self, hook: fn(&mut AcaciaRenderer)) {
        if self
            .baseline_hooks
            .iter()
            .any(|&registered| std::ptr::fn_addr_eq(registered, hook))
        {
            return;
        }
        self.baseline_hooks.push(hook);
        if self.baseline.is_some() {
            log_registered_after_assembly("baseline_hook".to_owned());
            let hooks = self.baseline_hooks.clone();
            if let Some(baseline) = &mut self.baseline {
                apply_hooks_to_baseline(&hooks, baseline);
            }
        }
    }

    /// Run every registered baseline hook on `baseline`'s live renderer and
    /// each kind renderer in deterministic kind order.
    pub(crate) fn apply_baseline_hooks(&self, baseline: &mut AssemblyBaseline) {
        apply_hooks_to_baseline(&self.baseline_hooks, baseline);
    }

    fn run_baseline_hooks_on(&self, pipeline: &mut AcaciaRenderer) {
        run_hooks_to_fixed_point(&self.baseline_hooks, pipeline);
    }

    pub fn insert_kind(&mut self, kind: CameraSourceKind, mut pipeline: AcaciaRenderer) {
        if let Some(initializers) = self.initializers.get(&kind) {
            for initialize in initializers {
                initialize(&mut pipeline);
            }
        }
        if self.baseline.is_some() {
            log_registered_after_assembly(format!("{kind:?}"));
            self.run_baseline_hooks_on(&mut pipeline);
            if let Some(baseline) = &mut self.baseline {
                baseline.kinds.insert(kind, pipeline.clone());
            }
        }
        self.kinds.insert(kind, pipeline);
    }

    pub fn remove_kind(&mut self, kind: CameraSourceKind) -> Option<AcaciaRenderer> {
        if let Some(baseline) = &mut self.baseline {
            baseline.kinds.remove(&kind);
        }
        self.kinds.remove(&kind)
    }

    /// Apply the renderer-level settings of `kind`'s default renderer with
    /// `apply` each time the renderers are assembled, once that renderer
    /// is composed.
    pub fn register_kind_settings(&mut self, kind: CameraSourceKind, apply: fn(&mut World, &AcaciaRendererConfig)) {
        let settings = self.settings.entry(kind).or_default();
        if settings
            .iter()
            .any(|&registered| std::ptr::fn_addr_eq(registered, apply))
        {
            return;
        }
        settings.push(apply);
        if self.baseline.is_some() {
            log_registered_after_assembly(format!("{kind:?}"));
        }
    }

    /// The settings hooks of `kind`, in the order they were registered.
    pub(crate) fn kind_settings(&self, kind: CameraSourceKind) -> Vec<KindRendererSettings> {
        self.settings.get(&kind).cloned().unwrap_or_default()
    }

    /// What assembly composes from, once the renderers were assembled.
    pub(crate) fn baseline(&self) -> Option<&AssemblyBaseline> {
        self.baseline.as_ref()
    }

    /// The renderer of each kind that has one of its own.
    pub(crate) fn kind_renderers(&self) -> &HashMap<CameraSourceKind, AcaciaRenderer> {
        &self.kinds
    }

    /// Hold what an assembly composed: `kinds`, the baked `renderers` and
    /// the `defaults` replace those held before, and `baseline` is what the
    /// next assembly composes from.
    pub(crate) fn assembled(
        &mut self,
        baseline: AssemblyBaseline,
        kinds: HashMap<CameraSourceKind, AcaciaRenderer>,
        renderers: HashMap<AssetId, AcaciaRenderer>,
        defaults: HashMap<CameraSourceKind, AssetId>,
        renderer_kinds: HashMap<AssetId, CameraSourceKind>,
    ) {
        self.baseline = Some(baseline);
        self.kinds = kinds;
        self.renderers = renderers;
        self.defaults = defaults;
        self.renderer_kinds = renderer_kinds;
        self.reported_bad_renderers.clear();
    }

    /// Hold the quality `level` an assembly of `manifest` composed at, and
    /// the renderer `substitutions` of that level. A level set that the
    /// manifest does not have gives way to automatic selection.
    pub(crate) fn assembled_at(
        &mut self,
        manifest: RendererManifest,
        level: Option<usize>,
        substitutions: HashMap<AssetId, AssetId>,
    ) {
        let chosen = self.quality.chosen.filter(|chosen| Some(*chosen) == level);
        self.quality = QualitySelection {
            manifest: Some(manifest),
            assembled: level,
            chosen,
            applied: chosen,
            substitutions,
        };
    }

    pub fn kind_renderer(&self, kind: CameraSourceKind) -> Option<&AcaciaRenderer> {
        self.kinds.get(&kind)
    }

    pub fn kind_renderer_mut(&mut self, kind: CameraSourceKind) -> Option<&mut AcaciaRenderer> {
        self.kinds.get_mut(&kind)
    }

    /// Render `kind`'s cameras in every frame
    /// [`crate::render_pipeline_system`] renders, in place of any registered
    /// before.
    pub fn register_kind_cameras(&mut self, kind: CameraSourceKind, cameras: KindCameras) {
        self.cameras.insert(kind, cameras);
    }

    /// Stop rendering `kind`'s cameras, returning their registration.
    pub fn remove_kind_cameras(&mut self, kind: CameraSourceKind) -> Option<KindCameras> {
        self.cameras.remove(&kind)
    }

    /// The registration of `kind`'s cameras, if they render.
    pub fn kind_cameras(&self, kind: CameraSourceKind) -> Option<KindCameras> {
        self.cameras.get(&kind).copied()
    }

    /// Every registered kind's cameras, in kind order.
    pub(crate) fn registered_kind_cameras(&self) -> Vec<KindCameras> {
        let mut kinds: Vec<_> = self.cameras.iter().collect();
        kinds.sort_unstable_by_key(|(kind, _)| **kind);
        kinds.into_iter().map(|(_, cameras)| *cameras).collect()
    }

    /// Register the scene visibility culler for `kind`, replacing any prior
    /// registration for that kind.
    pub fn register_kind_culler(&mut self, kind: CameraSourceKind, culler: KindCuller) {
        self.cullers.insert(kind, culler);
    }

    /// Collect the registered cullers selected by `kind` (either one specific
    /// kind or all registered kinds in deterministic kind order).
    pub(crate) fn cullers_for(&self, kind: Option<CameraSourceKind>) -> Vec<KindCuller> {
        match kind {
            Some(kind) => self.cullers.get(&kind).copied().into_iter().collect(),
            None => {
                let mut kinds: Vec<_> = self.cullers.iter().collect();
                kinds.sort_unstable_by_key(|(kind, _)| **kind);
                kinds.into_iter().map(|(_, culler)| *culler).collect()
            }
        }
    }

    /// Run registered kind cullers against `world` using `params`.
    pub fn cull(&self, world: &World, params: &CullingParams) -> CullingResults {
        if !params.view_matrix().is_finite() || !params.projection_matrix().is_finite() {
            return culling_results_from_visible(Vec::new(), params);
        }
        let mut visible = Vec::new();
        for culler in self.cullers_for(params.kind()) {
            visible.extend(culler(world, params));
        }
        culling_results_from_visible(visible, params)
    }

    /// Every baked renderer by renderer id, then every kind's.
    pub fn renderers(&self) -> impl Iterator<Item = &AcaciaRenderer> {
        let mut renderers: Vec<_> = self.renderers.iter().collect();
        renderers.sort_unstable_by_key(|(renderer, _)| renderer.value());
        let mut kinds: Vec<_> = self.kinds.iter().collect();
        kinds.sort_unstable_by_key(|(kind, _)| **kind);
        let renderers = renderers.into_iter().map(|(_, pipeline)| pipeline);
        renderers.chain(kinds.into_iter().map(|(_, pipeline)| pipeline))
    }
}

#[cfg(test)]
#[path = "tests/pipeline/mod.rs"]
mod tests;
