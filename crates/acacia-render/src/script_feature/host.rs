use std::collections::HashSet;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, OnceLock};

use acacia_core::AssetId;
use acacia_ecs::{Resource, World};

use crate::camera_source::CameraSourceKind;
use crate::config::RenderConfigError;
use crate::error::RenderGraphError;
use crate::feature::{AcaciaRenderFeature, ArcScriptFeatureAdapter, NativeRenderFeature, RenderPassEvent};
use crate::pipeline::{AcaciaRenderer, CameraRenderers, FeatureEntry};
use crate::render_graph::{RenderGraph, RenderGraphContext};

use super::types::AcaciaRenderCamera;

const MAX_INTERNED_SCRIPT_FEATURE_IDS: usize = 1024;

static INTERNED_IDS: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();

fn intern_feature_id(id: &str) -> Result<&'static str, ScriptFeatureSubmissionError> {
    if id.trim().is_empty() {
        return Err(ScriptFeatureSubmissionError::EmptyFeatureId);
    }
    let set = INTERNED_IDS.get_or_init(|| Mutex::new(HashSet::new()));
    let mut guard = set.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(&existing) = guard.get(id) {
        return Ok(existing);
    }
    if guard.len() >= MAX_INTERNED_SCRIPT_FEATURE_IDS {
        return Err(ScriptFeatureSubmissionError::TooManyScriptFeatures {
            max: MAX_INTERNED_SCRIPT_FEATURE_IDS,
        });
    }
    let leaked: &'static str = Box::leak(id.to_owned().into_boxed_str());
    guard.insert(leaked);
    Ok(leaked)
}

/// Errors returned when registering a script render feature.
#[derive(Debug, thiserror::Error)]
pub enum ScriptFeatureSubmissionError {
    #[error("script render feature ID must not be empty")]
    EmptyFeatureId,
    #[error("too many distinct script render feature IDs registered (maximum {max})")]
    TooManyScriptFeatures { max: usize },
    #[error("{0}")]
    Graph(#[from] RenderGraphError),
    #[error("{0}")]
    Config(#[from] RenderConfigError),
}

/// Host callback invoked during graph construction so managed render feature
/// assets add passes directly to [`RenderGraph`].
pub trait ScriptFeatureCallback: Send + Sync + 'static {
    fn add_passes(&self, feature_id: &str, graph: &mut RenderGraph, ctx: &RenderGraphContext<'_>);

    fn add_frame_passes(&self, _feature_id: &str, _graph: &mut RenderGraph, _ctx: &RenderGraphContext<'_>) {}
}

/// ECS resource holding the installed host callback for managed render features.
#[derive(Clone)]
pub struct ScriptFeatureHost {
    callback: Arc<dyn ScriptFeatureCallback>,
}

impl Resource for ScriptFeatureHost {}

impl ScriptFeatureHost {
    pub fn new(callback: Arc<dyn ScriptFeatureCallback>) -> Self {
        Self { callback }
    }

    pub fn invoke_add_passes(&self, feature_id: &str, graph: &mut RenderGraph, ctx: &RenderGraphContext<'_>) {
        if catch_unwind(AssertUnwindSafe(|| self.callback.add_passes(feature_id, graph, ctx))).is_err() {
            tracing::error!("script render feature host callback panicked in add_passes for \"{feature_id}\"");
        }
    }

    pub fn invoke_add_frame_passes(&self, feature_id: &str, graph: &mut RenderGraph, ctx: &RenderGraphContext<'_>) {
        if catch_unwind(AssertUnwindSafe(|| {
            self.callback.add_frame_passes(feature_id, graph, ctx)
        }))
        .is_err()
        {
            tracing::error!("script render feature host callback panicked in add_frame_passes for \"{feature_id}\"");
        }
    }
}

/// Install a host callback that drives managed render feature assets on the live [`RenderGraph`].
pub fn install_script_feature_host(world: &mut World, callback: Arc<dyn ScriptFeatureCallback>) {
    world.insert_resource(ScriptFeatureHost::new(callback));
}

/// Current camera snapshot installed by the frame driver before building an output graph.
#[derive(Clone)]
pub(crate) struct CurrentScriptRenderCamera(pub(crate) AcaciaRenderCamera);

impl Resource for CurrentScriptRenderCamera {}

#[derive(Clone)]
struct RegisteredScriptFeature {
    kind: CameraSourceKind,
    renderer: Option<AssetId>,
    feature: Arc<dyn NativeRenderFeature>,
}

/// Registered script render features preserved across [`crate::config::assemble_renderers`].
#[derive(Default)]
pub struct RegisteredScriptFeatures {
    registered: Vec<RegisteredScriptFeature>,
}

impl Resource for RegisteredScriptFeatures {}

impl RegisteredScriptFeatures {
    fn upsert_registration(
        &mut self,
        kind: CameraSourceKind,
        renderer: Option<AssetId>,
        feature: Arc<dyn NativeRenderFeature>,
    ) {
        let id = feature.id();
        let normalized = renderer.filter(|asset| *asset != AssetId::NIL);
        if let Some(existing) = self
            .registered
            .iter_mut()
            .find(|entry| entry.kind == kind && entry.renderer == normalized && entry.feature.id() == id)
        {
            existing.feature = feature;
        } else {
            self.registered.push(RegisteredScriptFeature {
                kind,
                renderer: normalized,
                feature,
            });
        }
    }
}

/// Full metadata descriptor for registering a host-driven render feature.
#[derive(Debug, Clone)]
pub struct HostRenderFeatureDesc {
    pub id: String,
    pub name: String,
    pub description: String,
    pub event: Option<RenderPassEvent>,
    pub order: i32,
    pub is_active: bool,
    pub in_capture: bool,
    pub rendering_paths: crate::RenderingPaths,
    pub jitter: bool,
    pub reads_motion: bool,
    pub drawn_on_demand: bool,
    pub draws_once_per_frame: bool,
}

struct HostRenderFeature {
    id: &'static str,
    name: String,
    description: String,
    event: Option<RenderPassEvent>,
    order: i32,
    is_active: bool,
    in_capture: bool,
    rendering_paths: crate::RenderingPaths,
    jitter: bool,
    reads_motion: bool,
    drawn_on_demand: bool,
    draws_once_per_frame: bool,
}

impl AcaciaRenderFeature for HostRenderFeature {
    fn id(&self) -> &'static str {
        self.id
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn description(&self) -> &str {
        &self.description
    }

    fn event(&self) -> Option<RenderPassEvent> {
        self.event
    }

    fn order(&self) -> i32 {
        self.order
    }

    fn is_active(&self) -> bool {
        self.is_active
    }

    fn in_capture(&self) -> bool {
        self.in_capture
    }

    fn rendering_paths(&self) -> crate::RenderingPaths {
        self.rendering_paths
    }

    fn jitter(&self) -> bool {
        self.jitter
    }

    fn reads_motion(&self) -> bool {
        self.reads_motion
    }

    fn drawn_on_demand(&self) -> bool {
        self.drawn_on_demand
    }

    fn draws_once_per_frame(&self) -> bool {
        self.draws_once_per_frame
    }

    fn add_passes(&self, graph: &mut RenderGraph, ctx: &RenderGraphContext<'_>) {
        let Some(host) = ctx
            .world
            .and_then(|world| world.get_resource::<ScriptFeatureHost>())
            .map(|host| host.clone())
        else {
            return;
        };
        host.invoke_add_passes(self.id, graph, ctx);
    }

    fn add_frame_passes(&self, graph: &mut RenderGraph, ctx: &RenderGraphContext<'_>) {
        let Some(host) = ctx
            .world
            .and_then(|world| world.get_resource::<ScriptFeatureHost>())
            .map(|host| host.clone())
        else {
            return;
        };
        host.invoke_add_frame_passes(self.id, graph, ctx);
    }
}

impl NativeRenderFeature for HostRenderFeature {}

struct GuardedScriptFeature {
    inner: ArcScriptFeatureAdapter,
}

impl AcaciaRenderFeature for GuardedScriptFeature {
    fn id(&self) -> &'static str {
        self.inner.id()
    }

    fn name(&self) -> &str {
        self.inner.name()
    }

    fn description(&self) -> &str {
        self.inner.description()
    }

    fn event(&self) -> Option<RenderPassEvent> {
        self.inner.event()
    }

    fn order(&self) -> i32 {
        self.inner.order()
    }

    fn is_active(&self) -> bool {
        self.inner.is_active()
    }

    fn in_capture(&self) -> bool {
        self.inner.in_capture()
    }

    fn rendering_paths(&self) -> crate::RenderingPaths {
        self.inner.rendering_paths()
    }

    fn jitter(&self) -> bool {
        self.inner.jitter()
    }

    fn reads_motion(&self) -> bool {
        self.inner.reads_motion()
    }

    fn drawn_on_demand(&self) -> bool {
        self.inner.drawn_on_demand()
    }

    fn draws_once_per_frame(&self) -> bool {
        self.inner.draws_once_per_frame()
    }

    fn add_passes(&self, graph: &mut RenderGraph, ctx: &RenderGraphContext<'_>) {
        if catch_unwind(AssertUnwindSafe(|| self.inner.add_passes(graph, ctx))).is_err() {
            tracing::error!("Rust script render feature \"{}\" panicked in add_passes", self.id());
        }
    }

    fn add_frame_passes(&self, graph: &mut RenderGraph, ctx: &RenderGraphContext<'_>) {
        if catch_unwind(AssertUnwindSafe(|| self.inner.add_frame_passes(graph, ctx))).is_err() {
            tracing::error!(
                "Rust script render feature \"{}\" panicked in add_frame_passes",
                self.id()
            );
        }
    }
}

impl NativeRenderFeature for GuardedScriptFeature {}

fn ensure_registered_features(world: &mut World) {
    if world.get_resource::<RegisteredScriptFeatures>().is_none() {
        world.insert_resource(RegisteredScriptFeatures::default());
    }
}

fn place_feature(
    world: &mut World,
    kind: CameraSourceKind,
    renderer: Option<AssetId>,
    feature: Arc<dyn NativeRenderFeature>,
) -> Result<(), RenderConfigError> {
    let normalized = renderer.filter(|id| *id != AssetId::NIL);
    let entry = FeatureEntry::from_arc(feature.clone(), true);

    let placed = apply_to_addressed_renderer(world, kind, normalized, |pipeline| {
        let _ = pipeline.take(feature.id());
        pipeline.place(entry);
    });
    if !placed {
        return Err(RenderConfigError::RendererNotFound {
            kind,
            renderer: normalized,
        });
    }
    Ok(())
}

fn apply_to_addressed_renderer(
    world: &mut World,
    kind: CameraSourceKind,
    renderer: Option<AssetId>,
    f: impl FnOnce(&mut AcaciaRenderer),
) -> bool {
    let has_live = world.get_resource::<AcaciaRenderer>().is_some();
    if let Some(mut renderers) = world.get_resource_mut::<CameraRenderers>() {
        if let Some(id) = renderer {
            let id = renderers.substitute(id);
            if let Some(pipeline) = renderers.renderer_mut(id) {
                f(pipeline);
                return true;
            }
            if renderers.default_renderer(kind) == Some(id) {
                if let Some(pipeline) = renderers.kind_renderer_mut(kind) {
                    f(pipeline);
                    return true;
                }
                if has_live && (renderers.live_kind() == Some(kind) || renderers.live_kind().is_none()) {
                    f(&mut world.resource_mut::<AcaciaRenderer>());
                    return true;
                }
            }
            return false;
        }
        if let Some(pipeline) = renderers.kind_renderer_mut(kind) {
            f(pipeline);
            return true;
        }
        if has_live
            && (renderers.live_kind() == Some(kind) || renderers.live_kind().is_none() || !renderers.is_assembled())
        {
            f(&mut world.resource_mut::<AcaciaRenderer>());
            return true;
        }
        return false;
    }
    if renderer.is_none() && has_live {
        f(&mut world.resource_mut::<AcaciaRenderer>());
        return true;
    }
    false
}

/// Register a Rust [`AcaciaRenderFeature`] into the addressed renderer at its
/// `(event, order, id)`.
pub fn register_render_feature(
    world: &mut World,
    kind: CameraSourceKind,
    renderer: Option<AssetId>,
    feature: Arc<dyn AcaciaRenderFeature>,
) -> Result<(), ScriptFeatureSubmissionError> {
    if feature.id().trim().is_empty() {
        return Err(ScriptFeatureSubmissionError::EmptyFeatureId);
    }
    let wrapped: Arc<dyn NativeRenderFeature> = Arc::new(GuardedScriptFeature {
        inner: ArcScriptFeatureAdapter(feature),
    });
    place_feature(world, kind, renderer, wrapped.clone())?;
    ensure_registered_features(world);
    world
        .resource_mut::<RegisteredScriptFeatures>()
        .upsert_registration(kind, renderer, wrapped);
    Ok(())
}

/// Register a host-driven render feature (e.g. a C# `AcaciaRenderFeatureAsset`
/// subclass) into the addressed renderer at `(event, order, feature_id)`.
pub fn register_host_render_feature(
    world: &mut World,
    kind: CameraSourceKind,
    renderer: Option<AssetId>,
    feature_id: &str,
    name: &str,
    event: RenderPassEvent,
    order: i32,
) -> Result<(), ScriptFeatureSubmissionError> {
    register_host_render_feature_with_desc(
        world,
        kind,
        renderer,
        HostRenderFeatureDesc {
            id: feature_id.to_owned(),
            name: name.to_owned(),
            description: String::new(),
            event: Some(event),
            order,
            is_active: true,
            in_capture: true,
            rendering_paths: crate::RenderingPaths::ALL,
            jitter: false,
            reads_motion: false,
            drawn_on_demand: false,
            draws_once_per_frame: false,
        },
    )
}

/// Register a host-driven render feature with full [`AcaciaRenderFeature`] metadata.
pub fn register_host_render_feature_with_desc(
    world: &mut World,
    kind: CameraSourceKind,
    renderer: Option<AssetId>,
    desc: HostRenderFeatureDesc,
) -> Result<(), ScriptFeatureSubmissionError> {
    let id = intern_feature_id(&desc.id)?;
    let display_name = if desc.name.trim().is_empty() {
        desc.id.clone()
    } else {
        desc.name
    };
    let feature: Arc<dyn NativeRenderFeature> = Arc::new(HostRenderFeature {
        id,
        name: display_name,
        description: desc.description,
        event: desc.event,
        order: desc.order,
        is_active: desc.is_active,
        in_capture: desc.in_capture,
        rendering_paths: desc.rendering_paths,
        jitter: desc.jitter,
        reads_motion: desc.reads_motion,
        drawn_on_demand: desc.drawn_on_demand,
        draws_once_per_frame: desc.draws_once_per_frame,
    });
    place_feature(world, kind, renderer, feature.clone())?;
    ensure_registered_features(world);
    world
        .resource_mut::<RegisteredScriptFeatures>()
        .upsert_registration(kind, renderer, feature);
    Ok(())
}

/// Replay registered script features after [`crate::config::assemble_renderers`].
pub(crate) fn replay_script_features(world: &mut World) {
    let entries = world
        .get_resource::<RegisteredScriptFeatures>()
        .map(|store| store.registered.clone())
        .unwrap_or_default();
    for entry in entries {
        if let Err(error) = place_feature(world, entry.kind, entry.renderer, entry.feature) {
            tracing::warn!("replaying script render feature failed: {error}");
        }
    }
}
