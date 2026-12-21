use std::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, OnceLock};

use acacia_core::{AssetId, Entity};
use acacia_ecs::{Resource, World};

use crate::camera::{CurrentRenderCamera, CurrentRenderCameraOutput};
use crate::camera_source::CameraSourceKind;
use crate::config::RenderConfigError;
use crate::feature::{AcaciaRenderFeature, RenderPassEvent};
use crate::graph::RhiRenderGraph;
use crate::pipeline::{AcaciaRenderer, CameraRenderers, FeatureEntry};

use super::codec::{ScriptPassBuffer, decode_pass_buffer, encode_pass_buffer};
use super::record::record_script_passes;
use super::types::{AcaciaRenderCamera, AcaciaRenderFeatureScript, AcaciaRenderPasses, ScriptPassError};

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

/// Errors returned when registering or submitting a script render feature.
#[derive(Debug, thiserror::Error)]
pub enum ScriptFeatureSubmissionError {
    #[error("script render feature ID must not be empty")]
    EmptyFeatureId,
    #[error("too many distinct script render feature IDs registered (maximum {max})")]
    TooManyScriptFeatures { max: usize },
    #[error("{0}")]
    Pass(#[from] ScriptPassError),
    #[error("{0}")]
    Config(#[from] RenderConfigError),
}

/// Host callback invoked during graph construction to gather a script
/// feature's per-camera pass buffer (mirrors `UIListenerCallback`).
pub trait ScriptFeatureCallback: Send + Sync + 'static {
    fn collect_passes(&self, feature_id: &str, camera: &AcaciaRenderCamera) -> Option<Vec<u8>>;
}

/// ECS resource holding the installed host callback for script render features.
#[derive(Clone)]
pub struct ScriptFeatureHost {
    callback: Arc<dyn ScriptFeatureCallback>,
}

impl Resource for ScriptFeatureHost {}

impl ScriptFeatureHost {
    pub fn new(callback: Arc<dyn ScriptFeatureCallback>) -> Self {
        Self { callback }
    }

    pub fn collect_passes(&self, feature_id: &str, camera: &AcaciaRenderCamera) -> Option<Vec<u8>> {
        match catch_unwind(AssertUnwindSafe(|| self.callback.collect_passes(feature_id, camera))) {
            Ok(result) => result,
            Err(_) => {
                tracing::error!("script render feature host callback panicked for \"{feature_id}\"");
                None
            }
        }
    }
}

/// Install a host callback that produces per-camera pass buffers for script features.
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
    feature: Arc<ScriptRenderFeature>,
}

/// Per-camera submitted pass buffers and registered script features stored on [`World`].
#[derive(Default)]
pub struct ScriptFeaturePassBuffers {
    buffers: HashMap<(&'static str, Option<Entity>), ScriptPassBuffer>,
    registered: Vec<RegisteredScriptFeature>,
    last_errors: Mutex<Vec<(&'static str, ScriptPassError)>>,
}

impl Resource for ScriptFeaturePassBuffers {}

impl ScriptFeaturePassBuffers {
    pub fn get(&self, feature_id: &'static str, camera: Option<Entity>) -> Option<&ScriptPassBuffer> {
        self.buffers
            .get(&(feature_id, camera))
            .or_else(|| self.buffers.get(&(feature_id, None)))
    }

    /// Errors recorded while encoding, decoding or recording script feature passes
    /// during the most recent graph build.
    pub fn take_errors(&self) -> Vec<(&'static str, ScriptPassError)> {
        let mut guard = self.last_errors.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        std::mem::take(&mut *guard)
    }

    fn record_error(&self, feature_id: &'static str, error: ScriptPassError) {
        tracing::error!("script render feature \"{feature_id}\" failed: {error}");
        let mut guard = self.last_errors.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.push((feature_id, error));
    }

    fn upsert_registration(
        &mut self,
        kind: CameraSourceKind,
        renderer: Option<AssetId>,
        feature: Arc<ScriptRenderFeature>,
    ) {
        let id = feature.id;
        let normalized = renderer.filter(|asset| *asset != AssetId::NIL);
        if let Some(existing) = self
            .registered
            .iter_mut()
            .find(|entry| entry.kind == kind && entry.renderer == normalized && entry.feature.id == id)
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

enum ScriptFeatureSource {
    Rust(Arc<dyn AcaciaRenderFeatureScript>),
    Submitted,
}

struct ScriptRenderFeature {
    id: &'static str,
    name: String,
    event: RenderPassEvent,
    order: i32,
    source: ScriptFeatureSource,
}

impl ScriptRenderFeature {
    fn resolve_camera(graph: &RhiRenderGraph, world: &World) -> AcaciaRenderCamera {
        if let Some(current) = world.get_resource::<CurrentScriptRenderCamera>() {
            return current.0.clone();
        }
        let (_, _, width, height) = graph.viewport_rect();
        let mut camera = AcaciaRenderCamera::new(width, height);
        if let Some(current) = world.get_resource::<CurrentRenderCamera>() {
            camera = camera
                .with_entity(current.entity)
                .with_kind(current.kind)
                .with_is_main(current.is_main)
                .with_culling_mask(current.culling_mask);
        }
        if let Some(output) = world.get_resource::<CurrentRenderCameraOutput>() {
            camera = camera
                .with_clear_mode(output.clear_mode)
                .with_is_capture(output.capture);
        }
        camera
    }

    fn report_error(&self, world: &World, error: ScriptPassError) {
        if let Some(store) = world.get_resource::<ScriptFeaturePassBuffers>() {
            store.record_error(self.id, error);
        } else {
            tracing::error!("script render feature \"{}\" failed: {error}", self.id);
        }
    }
}

impl AcaciaRenderFeature for ScriptRenderFeature {
    fn id(&self) -> &'static str {
        self.id
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(self.event)
    }

    fn order(&self) -> i32 {
        self.order
    }

    fn build(&self, graph: &mut RhiRenderGraph, world: &World) {
        let camera = Self::resolve_camera(graph, world);
        let decoded = match &self.source {
            ScriptFeatureSource::Rust(script) => {
                let mut passes = AcaciaRenderPasses::new();
                if catch_unwind(AssertUnwindSafe(|| script.add_passes(&mut passes, &camera))).is_err() {
                    tracing::error!("Rust script render feature \"{}\" panicked in add_passes", self.id);
                    return;
                }
                if passes.is_empty() {
                    return;
                }
                let encoded = match encode_pass_buffer(&passes) {
                    Ok(bytes) => bytes,
                    Err(error) => {
                        self.report_error(world, error);
                        return;
                    }
                };
                match decode_pass_buffer(&encoded) {
                    Ok(buffer) => Some(buffer),
                    Err(error) => {
                        self.report_error(world, error);
                        return;
                    }
                }
            }
            ScriptFeatureSource::Submitted => {
                if let Some(host) = world.get_resource::<ScriptFeatureHost>()
                    && let Some(bytes) = host.collect_passes(self.id, &camera)
                {
                    match decode_pass_buffer(&bytes) {
                        Ok(buffer) => Some(buffer),
                        Err(error) => {
                            self.report_error(world, error);
                            return;
                        }
                    }
                } else {
                    world
                        .get_resource::<ScriptFeaturePassBuffers>()
                        .and_then(|store| store.get(self.id, camera.entity()).cloned())
                }
            }
        };

        let Some(buffer) = decoded else {
            return;
        };
        if let Err(error) = record_script_passes(graph, world, &buffer) {
            self.report_error(world, error);
        }
    }
}

fn ensure_pass_buffers(world: &mut World) {
    if world.get_resource::<ScriptFeaturePassBuffers>().is_none() {
        world.insert_resource(ScriptFeaturePassBuffers::default());
    }
}

fn place_script_feature(
    world: &mut World,
    kind: CameraSourceKind,
    renderer: Option<AssetId>,
    feature: Arc<ScriptRenderFeature>,
) -> Result<(), RenderConfigError> {
    let normalized = renderer.filter(|id| *id != AssetId::NIL);
    let mut entry = FeatureEntry::from_arc(feature.clone(), true);
    entry.event = Some(feature.event);
    entry.order = feature.order;

    let placed = apply_to_addressed_renderer(world, kind, normalized, |pipeline| {
        let _ = pipeline.take(feature.id);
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
    if let Some(renderers) = world.get_resource_mut::<CameraRenderers>() {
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
                    f(world.resource_mut::<AcaciaRenderer>());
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
            f(world.resource_mut::<AcaciaRenderer>());
            return true;
        }
        return false;
    }
    if renderer.is_none() && has_live {
        f(world.resource_mut::<AcaciaRenderer>());
        return true;
    }
    false
}

/// Register a Rust [`AcaciaRenderFeatureScript`] into the addressed renderer at
/// its `(event, order, id)`.
pub fn register_script_feature(
    world: &mut World,
    kind: CameraSourceKind,
    renderer: Option<AssetId>,
    script: Arc<dyn AcaciaRenderFeatureScript>,
) -> Result<(), ScriptFeatureSubmissionError> {
    let id = intern_feature_id(script.id())?;
    let name = script.name().to_owned();
    let event = script.event();
    let order = script.order();
    let feature = Arc::new(ScriptRenderFeature {
        id,
        name,
        event,
        order,
        source: ScriptFeatureSource::Rust(script),
    });
    place_script_feature(world, kind, renderer, feature.clone())?;
    ensure_pass_buffers(world);
    world
        .resource_mut::<ScriptFeaturePassBuffers>()
        .upsert_registration(kind, renderer, feature);
    Ok(())
}

/// Validate and store a versioned per-camera pass buffer for a script feature
/// (e.g. a C# `AcaciaRenderFeatureAsset` subclass) and place the feature into
/// the addressed renderer at `(event, order, feature_id)`.
#[expect(clippy::too_many_arguments, reason = "matches the C ABI submission parameters")]
pub fn submit_script_feature_passes(
    world: &mut World,
    kind: CameraSourceKind,
    renderer: Option<AssetId>,
    feature_id: &str,
    event: RenderPassEvent,
    order: i32,
    camera: Option<Entity>,
    buffer_bytes: &[u8],
) -> Result<(), ScriptFeatureSubmissionError> {
    let id = intern_feature_id(feature_id)?;
    let decoded = decode_pass_buffer(buffer_bytes)?;
    let feature = Arc::new(ScriptRenderFeature {
        id,
        name: feature_id.to_owned(),
        event,
        order,
        source: ScriptFeatureSource::Submitted,
    });
    place_script_feature(world, kind, renderer, feature.clone())?;
    ensure_pass_buffers(world);
    let store = world.resource_mut::<ScriptFeaturePassBuffers>();
    store.buffers.insert((id, camera), decoded);
    store.upsert_registration(kind, renderer, feature);
    Ok(())
}

/// Replay registered script features after [`assemble_renderers`](crate::config::assemble_renderers).
pub(crate) fn replay_script_features(world: &mut World) {
    let entries = world
        .get_resource::<ScriptFeaturePassBuffers>()
        .map(|store| store.registered.clone())
        .unwrap_or_default();
    for entry in entries {
        if let Err(error) = place_script_feature(world, entry.kind, entry.renderer, entry.feature) {
            tracing::warn!("replaying script render feature failed: {error}");
        }
    }
}
