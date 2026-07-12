//! Typed `.acaciadata` importer.
//!
//! Most data assets are copied as TOML after reading their `type = "..."`
//! header into the registry. Runtime asset types that need baked cache formats
//! are converted here while keeping `.acaciadata` as the public authoring file.

use std::collections::HashMap;
#[cfg(feature = "acacia-graph")]
use std::collections::HashSet;
use std::fs;
#[cfg(feature = "acacia-graph")]
use std::fs::{File, OpenOptions};
#[cfg(feature = "acacia-graph")]
use std::io::Write;
use std::path::Path;
#[cfg(feature = "acacia-graph")]
use std::path::PathBuf;
use std::sync::Arc;

#[cfg(feature = "acacia-animation")]
use acacia_animation::clip::{LoopMode as LoopMode3D, RootMotionTrack};
#[cfg(feature = "acacia-animation")]
use acacia_animation::{AnimationCurve, BoneTrack, InterpolationMode, Keyframe, MorphTrack};
#[cfg(any(
    feature = "acacia-animation",
    feature = "acacia-graph",
    feature = "acacia-render2d"
))]
use acacia_asset::{hash_bytes, ImportOutput};
use acacia_asset::{
    hash_file, read_acaciadata_type_header, AssetRegistryError, ImportContext, ImportResult,
    Importer,
};
#[cfg(any(
    feature = "acacia-animation",
    feature = "acacia-graph",
    feature = "acacia-render2d",
    test
))]
use acacia_core::AssetId;
#[cfg(feature = "acacia-graph")]
use acacia_graph::{
    DiagnosticSeverity, GraphAssetResolveError, GraphAssetResolver, GraphCompileContext,
    GraphCompileFailure, GraphCompileOutput, GraphCompilerRegistry, GraphDiagnostics,
    GraphSourceDocument, GraphTargetProfile,
};
#[cfg(feature = "acacia-graph")]
use acacia_graph::{
    GraphAuxiliaryOutput, GraphDocument, GraphValue, PortCapacity, PortDirection, VariableScope,
};
#[cfg(feature = "acacia-graph")]
use acacia_graph_view_build::{
    encode_graph_view_asset, GraphViewDescriptorSnapshot, GraphViewEdgeId, GraphViewEdgeSnapshot,
    GraphViewEndpointSnapshot, GraphViewGraphId, GraphViewGroupId, GraphViewGroupSnapshot,
    GraphViewNodeId, GraphViewNodeSnapshot, GraphViewNoteId, GraphViewNoteSnapshot,
    GraphViewPortCapacity, GraphViewPortDirection, GraphViewPortId, GraphViewPortSnapshot,
    GraphViewSnapshot, GraphViewVariableId, GraphViewVariableScope, GraphViewVariableSnapshot,
    GRAPH_VIEW_ENCODER_VERSION,
};
#[cfg(feature = "acacia-render2d")]
use acacia_render2d::{
    sprite_asset::StoredAnimationClip2D, LoopMode as LoopMode2D, PlaybackDirection,
};
#[cfg(feature = "acacia-animation")]
use glam::{Quat, Vec3};
#[cfg(any(feature = "acacia-animation", feature = "acacia-render2d"))]
use serde::Deserialize;

pub const ACACIADATA_IMPORTER_VERSION: &str = "2";
const GRAPH_SOURCE_TYPE_NAME: &str = "Graph";
#[cfg(feature = "acacia-graph")]
const GRAPH_HANDLER_VERSION: &str = "2";
#[cfg(feature = "acacia-graph")]
const GRAPH_VIEW_OUTPUT_NAME: &str = "view";
#[cfg(feature = "acacia-graph")]
const GRAPH_VIEW_RUNTIME_TYPE: &str = "GraphView";
#[cfg(feature = "acacia-render2d")]
const ANIMATION_CLIP_2D_SCHEMA: &str = "acacia.animation_clip_2d.v1";
#[cfg(feature = "acacia-animation")]
const ANIMATION_CLIP_3D_SCHEMA: &str = "acacia.animation_clip_3d.v1";

#[cfg(feature = "acacia-render2d")]
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationClip2DDocument {
    #[serde(rename = "type")]
    type_name: String,
    schema: String,
    #[serde(default, rename = "name")]
    _name: Option<String>,
    frame_duration: f32,
    loop_mode: LoopMode2D,
    #[serde(default)]
    direction: PlaybackDirection,
    frames: Vec<AnimationClip2DFrame>,
}

#[cfg(feature = "acacia-render2d")]
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationClip2DFrame {
    sprite: String,
    #[serde(default)]
    duration: Option<f32>,
}

#[cfg(feature = "acacia-animation")]
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationClip3DDocument {
    #[serde(rename = "type")]
    type_name: String,
    schema: String,
    #[serde(default, rename = "name")]
    _name: Option<String>,
    duration: f32,
    sample_rate: f32,
    #[serde(default = "default_loop_mode_once")]
    loop_mode: LoopMode3D,
    #[serde(default)]
    skeleton: Option<AssetId>,
    #[serde(default)]
    tracks: Vec<AnimationClip3DBoneTrackDocument>,
    #[serde(default)]
    morph_tracks: Vec<AnimationClip3DMorphTrackDocument>,
    #[serde(default)]
    root_motion: Option<AnimationClip3DRootMotionDocument>,
}

#[cfg(feature = "acacia-animation")]
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationClip3DBoneTrackDocument {
    bone_index: u16,
    translations: AnimationCurveDocument<[f32; 3]>,
    rotations: AnimationCurveDocument<[f32; 4]>,
    scales: AnimationCurveDocument<[f32; 3]>,
}

#[cfg(feature = "acacia-animation")]
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationClip3DMorphTrackDocument {
    target_name: String,
    weights: AnimationCurveDocument<f32>,
}

#[cfg(feature = "acacia-animation")]
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationClip3DRootMotionDocument {
    translations: AnimationCurveDocument<[f32; 3]>,
    rotations: AnimationCurveDocument<[f32; 4]>,
}

#[cfg(feature = "acacia-animation")]
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationCurveDocument<T> {
    #[serde(default = "default_interpolation_linear")]
    interpolation: InterpolationMode,
    keyframes: Vec<AnimationKeyframeDocument<T>>,
}

#[cfg(feature = "acacia-animation")]
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationKeyframeDocument<T> {
    time: f32,
    value: T,
}

#[cfg(feature = "acacia-animation")]
fn default_loop_mode_once() -> LoopMode3D {
    LoopMode3D::Once
}

#[cfg(feature = "acacia-animation")]
fn default_interpolation_linear() -> InterpolationMode {
    InterpolationMode::Linear
}

#[cfg(feature = "acacia-animation")]
fn ensure_finite(value: f32, field: &str, source_path: &str) -> Result<f32, AssetRegistryError> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(AssetRegistryError::Import(format!(
            "{source_path} {field} must be finite"
        )))
    }
}

#[cfg(feature = "acacia-animation")]
fn vec3_from_array(
    value: [f32; 3],
    field: &str,
    source_path: &str,
) -> Result<Vec3, AssetRegistryError> {
    for (index, item) in value.iter().enumerate() {
        ensure_finite(*item, &format!("{field}[{index}]"), source_path)?;
    }
    Ok(Vec3::new(value[0], value[1], value[2]))
}

#[cfg(feature = "acacia-animation")]
fn quat_from_array(
    value: [f32; 4],
    field: &str,
    source_path: &str,
) -> Result<Quat, AssetRegistryError> {
    for (index, item) in value.iter().enumerate() {
        ensure_finite(*item, &format!("{field}[{index}]"), source_path)?;
    }
    let quat = Quat::from_xyzw(value[0], value[1], value[2], value[3]);
    if quat.length_squared() <= f32::EPSILON {
        return Err(AssetRegistryError::Import(format!(
            "{source_path} {field} must not be a zero quaternion"
        )));
    }
    Ok(quat.normalize())
}

#[cfg(feature = "acacia-animation")]
fn animation_curve_from_document<T, U>(
    curve: AnimationCurveDocument<T>,
    field: &str,
    source_path: &str,
    mut convert: impl FnMut(T, &str, &str) -> Result<U, AssetRegistryError>,
) -> Result<AnimationCurve<U>, AssetRegistryError>
where
    U: serde::Serialize,
{
    if curve.keyframes.is_empty() {
        return Err(AssetRegistryError::Import(format!(
            "{source_path} {field}.keyframes must contain at least one key"
        )));
    }

    let mut keyframes = Vec::with_capacity(curve.keyframes.len());
    for (index, keyframe) in curve.keyframes.into_iter().enumerate() {
        let key_field = format!("{field}.keyframes[{index}]");
        keyframes.push(Keyframe {
            time: ensure_finite(keyframe.time, &format!("{key_field}.time"), source_path)?,
            value: convert(keyframe.value, &format!("{key_field}.value"), source_path)?,
        });
    }
    Ok(AnimationCurve::new(keyframes, curve.interpolation))
}

#[cfg(feature = "acacia-animation")]
fn animation_curve_vec3_from_document(
    curve: AnimationCurveDocument<[f32; 3]>,
    field: &str,
    source_path: &str,
) -> Result<AnimationCurve<Vec3>, AssetRegistryError> {
    animation_curve_from_document(curve, field, source_path, vec3_from_array)
}

#[cfg(feature = "acacia-animation")]
fn animation_curve_quat_from_document(
    curve: AnimationCurveDocument<[f32; 4]>,
    field: &str,
    source_path: &str,
) -> Result<AnimationCurve<Quat>, AssetRegistryError> {
    animation_curve_from_document(curve, field, source_path, quat_from_array)
}

#[cfg(feature = "acacia-animation")]
fn animation_curve_f32_from_document(
    curve: AnimationCurveDocument<f32>,
    field: &str,
    source_path: &str,
) -> Result<AnimationCurve<f32>, AssetRegistryError> {
    animation_curve_from_document(curve, field, source_path, |value, field, source_path| {
        ensure_finite(value, field, source_path)
    })
}

/// One exact `type = "..."` handler inside the shared `.acaciadata` envelope.
///
/// Unknown ordinary types intentionally retain the legacy copy-through
/// behavior. `Graph` is different: the importer always reserves it with a
/// non-fallback handler, so authored topology can never be catalogued as a
/// runtime asset by accident.
pub trait AcaciaDataHandler: Send + Sync + 'static {
    fn type_name(&self) -> &'static str;

    fn version(&self) -> &'static str {
        "1"
    }

    fn fingerprint_salt(&self, _source: &Path) -> Result<String, AssetRegistryError> {
        Ok(self.version().to_owned())
    }

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError>;
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum AcaciaDataHandlerRegistryError {
    #[error("acaciadata handler type must not be empty or padded with whitespace")]
    InvalidTypeName,
    #[error("acaciadata handler conflict for type '{0}'")]
    Conflict(String),
}

#[derive(Clone, Default)]
pub struct AcaciaDataHandlerRegistry {
    handlers: HashMap<String, Arc<dyn AcaciaDataHandler>>,
}

impl AcaciaDataHandlerRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(
        &mut self,
        handler: Arc<dyn AcaciaDataHandler>,
    ) -> Result<(), AcaciaDataHandlerRegistryError> {
        let type_name = handler.type_name();
        if type_name.is_empty() || type_name.trim() != type_name {
            return Err(AcaciaDataHandlerRegistryError::InvalidTypeName);
        }
        if self.handlers.contains_key(type_name) {
            return Err(AcaciaDataHandlerRegistryError::Conflict(
                type_name.to_owned(),
            ));
        }
        self.handlers.insert(type_name.to_owned(), handler);
        Ok(())
    }

    pub fn get(&self, type_name: &str) -> Option<&Arc<dyn AcaciaDataHandler>> {
        self.handlers.get(type_name)
    }

    pub fn contains(&self, type_name: &str) -> bool {
        self.handlers.contains_key(type_name)
    }

    pub fn len(&self) -> usize {
        self.handlers.len()
    }

    pub fn is_empty(&self) -> bool {
        self.handlers.is_empty()
    }
}

pub struct AcaciaDataImporter {
    handlers: AcaciaDataHandlerRegistry,
}

impl Default for AcaciaDataImporter {
    fn default() -> Self {
        #[cfg(feature = "acacia-graph")]
        {
            Self::with_graph_compilers(GraphCompilerRegistry::new())
        }
        #[cfg(not(feature = "acacia-graph"))]
        {
            Self::with_graph_handler(Arc::new(UnsupportedTypedHandler {
                type_name: GRAPH_SOURCE_TYPE_NAME,
                package: "acacia-graph",
            }))
        }
    }
}

impl AcaciaDataImporter {
    #[cfg(feature = "acacia-graph")]
    pub fn with_graph_compilers(compilers: GraphCompilerRegistry) -> Self {
        Self::with_graph_handler(Arc::new(GraphAcaciaDataHandler { compilers }))
    }

    fn with_graph_handler(graph_handler: Arc<dyn AcaciaDataHandler>) -> Self {
        let mut handlers = AcaciaDataHandlerRegistry::new();
        handlers
            .register(graph_handler)
            .expect("the built-in Graph handler is unique and valid");

        #[cfg(feature = "acacia-render2d")]
        handlers
            .register(Arc::new(AnimationClip2DHandler))
            .expect("the built-in AnimationClip2D handler is unique and valid");
        #[cfg(not(feature = "acacia-render2d"))]
        handlers
            .register(Arc::new(UnsupportedTypedHandler {
                type_name: "AnimationClip2D",
                package: "acacia-render2d",
            }))
            .expect("the built-in AnimationClip2D handler is unique and valid");

        #[cfg(feature = "acacia-animation")]
        handlers
            .register(Arc::new(AnimationClip3DHandler))
            .expect("the built-in AnimationClip3D handler is unique and valid");
        #[cfg(not(feature = "acacia-animation"))]
        handlers
            .register(Arc::new(UnsupportedTypedHandler {
                type_name: "AnimationClip3D",
                package: "acacia-animation",
            }))
            .expect("the built-in AnimationClip3D handler is unique and valid");

        Self { handlers }
    }

    /// Register a package-owned typed handler. `Graph` cannot be replaced:
    /// the built-in reservation turns any such attempt into a conflict.
    pub fn register_handler(
        &mut self,
        handler: Arc<dyn AcaciaDataHandler>,
    ) -> Result<(), AcaciaDataHandlerRegistryError> {
        self.handlers.register(handler)
    }

    pub fn handlers(&self) -> &AcaciaDataHandlerRegistry {
        &self.handlers
    }
}

impl Importer for AcaciaDataImporter {
    fn id(&self) -> &'static str {
        "acaciadata"
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }

    fn version(&self) -> &'static str {
        ACACIADATA_IMPORTER_VERSION
    }

    fn fingerprint_salt(&self, source: &Path) -> Result<String, AssetRegistryError> {
        let type_name =
            read_acaciadata_type_header(source).unwrap_or_else(|| "TextAsset".to_owned());
        let selected = match self.handlers.get(&type_name) {
            Some(handler) => format!(
                "handler:{}:{}",
                type_name,
                handler.fingerprint_salt(source)?
            ),
            None => format!("copy:{type_name}"),
        };
        Ok(format!("{ACACIADATA_IMPORTER_VERSION}|{selected}"))
    }

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        let source = Path::new(&ctx.source_path);
        match read_acaciadata_type_header(source) {
            Some(type_name) => match self.handlers.get(&type_name) {
                Some(handler) => handler.import(ctx),
                None => copy_typed_acaciadata(ctx, type_name),
            },
            None => copy_typed_acaciadata(ctx, "TextAsset".to_string()),
        }
    }
}

#[cfg(feature = "acacia-render2d")]
struct AnimationClip2DHandler;

#[cfg(feature = "acacia-render2d")]
impl AcaciaDataHandler for AnimationClip2DHandler {
    fn type_name(&self) -> &'static str {
        "AnimationClip2D"
    }

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        import_animation_clip_2d(ctx)
    }
}

#[cfg(feature = "acacia-animation")]
struct AnimationClip3DHandler;

#[cfg(feature = "acacia-animation")]
impl AcaciaDataHandler for AnimationClip3DHandler {
    fn type_name(&self) -> &'static str {
        "AnimationClip3D"
    }

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        import_animation_clip_3d(ctx)
    }
}

#[cfg(any(
    not(feature = "acacia-animation"),
    not(feature = "acacia-graph"),
    not(feature = "acacia-render2d")
))]
struct UnsupportedTypedHandler {
    type_name: &'static str,
    package: &'static str,
}

#[cfg(any(
    not(feature = "acacia-animation"),
    not(feature = "acacia-graph"),
    not(feature = "acacia-render2d")
))]
impl AcaciaDataHandler for UnsupportedTypedHandler {
    fn type_name(&self) -> &'static str {
        self.type_name
    }

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        unsupported_typed_acaciadata(ctx, self.type_name, self.package)
    }
}

#[cfg(feature = "acacia-graph")]
struct GraphAcaciaDataHandler {
    compilers: GraphCompilerRegistry,
}

#[cfg(feature = "acacia-graph")]
impl AcaciaDataHandler for GraphAcaciaDataHandler {
    fn type_name(&self) -> &'static str {
        GRAPH_SOURCE_TYPE_NAME
    }

    fn version(&self) -> &'static str {
        GRAPH_HANDLER_VERSION
    }

    fn fingerprint_salt(&self, source: &Path) -> Result<String, AssetRegistryError> {
        let source_display = source.display().to_string();
        let bytes = fs::read(source)?;
        let graph_source = GraphSourceDocument::parse(&bytes).map_err(|error| {
            AssetRegistryError::Import(format!(
                "failed to parse Graph source '{}': {error}",
                source_display
            ))
        })?;
        let domain = &graph_source.graph().domain.key;
        let compiler = self.compilers.get(domain).ok_or_else(|| {
            AssetRegistryError::Import(format!(
                "Graph source '{}' uses domain '{}' but no Graph compiler is registered",
                source_display, domain
            ))
        })?;
        #[cfg(feature = "acacia-graph")]
        let graph_view = format!("|graph-view:{GRAPH_VIEW_ENCODER_VERSION}");
        #[cfg(not(feature = "acacia-graph"))]
        let graph_view = "|graph-view:disabled".to_owned();
        Ok(format!(
            "{GRAPH_HANDLER_VERSION}|domain:{domain}|compiler:{}{graph_view}",
            compiler.version()
        ))
    }

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        import_graph(ctx, &self.compilers)
    }
}

#[cfg(feature = "acacia-graph")]
struct ImportGraphAssetResolver<'a> {
    source_asset: AssetId,
    known_assets: &'a HashMap<String, AssetId>,
}

#[cfg(feature = "acacia-graph")]
impl GraphAssetResolver for ImportGraphAssetResolver<'_> {
    fn resolve(
        &mut self,
        asset: AssetId,
        _expected: Option<&acacia_graph::DescriptorRef>,
    ) -> Result<AssetId, GraphAssetResolveError> {
        if asset == AssetId::NIL {
            return Err(GraphAssetResolveError::Unresolved {
                asset,
                message: "the nil asset id is not a valid dependency".to_owned(),
            });
        }
        if asset == self.source_asset {
            return Err(GraphAssetResolveError::Unresolved {
                asset,
                message: "a Graph cannot depend on its own authored source".to_owned(),
            });
        }
        if !self.known_assets.values().any(|known| *known == asset) {
            return Err(GraphAssetResolveError::Unresolved {
                asset,
                message: "the asset id is not present in the project registry".to_owned(),
            });
        }
        Ok(asset)
    }
}

#[cfg(feature = "acacia-graph")]
fn import_graph(
    ctx: &mut ImportContext,
    compilers: &GraphCompilerRegistry,
) -> Result<ImportResult, AssetRegistryError> {
    let bytes = fs::read(&ctx.source_path)?;
    let source = GraphSourceDocument::parse(&bytes).map_err(|error| {
        AssetRegistryError::Import(format!(
            "failed to parse Graph source '{}': {error}",
            ctx.source_path
        ))
    })?;
    let domain = &source.graph().domain.key;
    let compiler = compilers.get(domain).ok_or_else(|| {
        AssetRegistryError::Import(format!(
            "Graph source '{}' uses domain '{}' but no Graph compiler is registered",
            ctx.source_path, domain
        ))
    })?;

    let mut target = GraphTargetProfile {
        name: ctx.active_profile.name.clone(),
        ..Default::default()
    };
    target.properties.insert(
        "profile_fingerprint".to_owned(),
        toml::Value::String(ctx.active_profile.fingerprint()),
    );
    target.properties.insert(
        "max_texture_size".to_owned(),
        toml::Value::Integer(i64::from(ctx.active_profile.max_texture_size)),
    );

    let mut resolver = ImportGraphAssetResolver {
        source_asset: ctx.asset_id,
        known_assets: &ctx.asset_ids_by_path,
    };
    let mut compile_context = GraphCompileContext::new(&target, &mut resolver);
    let compile_result = compiler.compile(source.graph(), &mut compile_context);
    let (context_dependencies, context_diagnostics) = compile_context.finish();

    let mut output = match compile_result {
        Ok(output) => output,
        Err(failure) => {
            return Err(graph_compile_failure(
                &ctx.source_path,
                domain.as_str(),
                failure,
                &context_diagnostics,
            ));
        }
    };
    if context_diagnostics.has_errors() {
        return Err(AssetRegistryError::Import(format!(
            "Graph compilation of '{}' for domain '{}' reported errors: {}",
            ctx.source_path,
            domain,
            graph_diagnostics_summary(&context_diagnostics)
        )));
    }

    #[cfg(feature = "acacia-graph")]
    append_graph_view_output(&source, &ctx.source_path, &mut output)?;

    validate_graph_compile_output(&ctx.source_path, &output)?;

    let mut dependencies = std::mem::take(&mut ctx.dependencies);
    dependencies.extend(context_dependencies);
    dependencies.extend(output.dependencies.iter().copied());
    let mut seen_dependencies = HashSet::new();
    dependencies.retain(|dependency| seen_dependencies.insert(*dependency));
    dependencies.sort_by_key(AssetId::uuid);

    install_graph_outputs(ctx, output, dependencies)
}

#[cfg(feature = "acacia-graph")]
fn append_graph_view_output(
    source: &GraphSourceDocument,
    source_path: &str,
    output: &mut GraphCompileOutput,
) -> Result<(), AssetRegistryError> {
    let title = Path::new(source_path)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.is_empty())
        .unwrap_or("Graph")
        .to_owned();
    let snapshot = graph_view_snapshot(source.graph(), title);
    let bytes = encode_graph_view_asset(&snapshot).map_err(|error| {
        AssetRegistryError::Import(format!(
            "failed to bake immutable GraphView for '{source_path}': {error}"
        ))
    })?;
    output.auxiliary_outputs.push(GraphAuxiliaryOutput {
        name: GRAPH_VIEW_OUTPUT_NAME.to_owned(),
        type_name: GRAPH_VIEW_RUNTIME_TYPE.to_owned(),
        bytes,
    });
    Ok(())
}

#[cfg(feature = "acacia-graph")]
fn graph_view_snapshot(graph: &GraphDocument, title: String) -> GraphViewSnapshot {
    GraphViewSnapshot {
        graph_id: GraphViewGraphId::from_uuid(graph.id.uuid()),
        domain: graph_view_descriptor(graph.domain.key.as_str()),
        domain_version: graph.domain_version,
        title,
        nodes: graph
            .nodes
            .iter()
            .map(|node| GraphViewNodeSnapshot {
                id: GraphViewNodeId::from_uuid(node.id.uuid()),
                descriptor: graph_view_descriptor(node.kind.key.as_str()),
                category: graph_view_category(node.kind.key.as_str()),
                icon: None,
                summary: None,
                position: node.position,
                size: node.authored_size.unwrap_or_else(|| {
                    let input_count = node
                        .ports
                        .iter()
                        .filter(|port| port.direction == PortDirection::Input)
                        .count();
                    let output_count = node
                        .ports
                        .iter()
                        .filter(|port| port.direction == PortDirection::Output)
                        .count();
                    let port_rows = input_count.max(output_count).max(1) as f32;
                    [
                        216.0,
                        (54.0 + port_rows * 22.0 + node.properties.len() as f32 * 30.0).max(74.0),
                    ]
                }),
                parent: node
                    .parent
                    .map(|parent| GraphViewNodeId::from_uuid(parent.uuid())),
                ports: node
                    .ports
                    .iter()
                    .map(|port| GraphViewPortSnapshot {
                        id: GraphViewPortId::from_uuid(port.id.uuid()),
                        descriptor: graph_view_descriptor(port.definition.key.as_str()),
                        data_type: graph_view_descriptor(port.data_type.key.as_str()),
                        direction: match port.direction {
                            PortDirection::Input => GraphViewPortDirection::Input,
                            PortDirection::Output => GraphViewPortDirection::Output,
                        },
                        capacity: match port.capacity {
                            PortCapacity::None => GraphViewPortCapacity::None,
                            PortCapacity::Single => GraphViewPortCapacity::Single,
                            PortCapacity::Multi => GraphViewPortCapacity::Multi,
                        },
                        order: port.order,
                        value_preview: port.default_value.as_ref().map(graph_view_value_preview),
                    })
                    .collect(),
            })
            .collect(),
        edges: graph
            .edges
            .iter()
            .map(|edge| GraphViewEdgeSnapshot {
                id: GraphViewEdgeId::from_uuid(edge.id.uuid()),
                descriptor: graph_view_descriptor(edge.kind.key.as_str()),
                from: GraphViewEndpointSnapshot {
                    node: GraphViewNodeId::from_uuid(edge.from.node.uuid()),
                    port: edge
                        .from
                        .port
                        .map(|port| GraphViewPortId::from_uuid(port.uuid())),
                },
                to: GraphViewEndpointSnapshot {
                    node: GraphViewNodeId::from_uuid(edge.to.node.uuid()),
                    port: edge
                        .to
                        .port
                        .map(|port| GraphViewPortId::from_uuid(port.uuid())),
                },
                order: edge.order,
            })
            .collect(),
        variables: graph
            .variables
            .iter()
            .map(|variable| GraphViewVariableSnapshot {
                id: GraphViewVariableId::from_uuid(variable.id.uuid()),
                name: variable.name.clone(),
                data_type: graph_view_descriptor(variable.data_type.key.as_str()),
                scope: match variable.scope {
                    VariableScope::Local => GraphViewVariableScope::Local,
                    VariableScope::Input => GraphViewVariableScope::Input,
                    VariableScope::Output => GraphViewVariableScope::Output,
                },
                order: variable.order,
                value_preview: variable
                    .default_value
                    .as_ref()
                    .map(graph_view_value_preview),
            })
            .collect(),
        groups: graph
            .groups
            .iter()
            .map(|group| GraphViewGroupSnapshot {
                id: GraphViewGroupId::from_uuid(group.id.uuid()),
                title: group.title.clone(),
                bounds: group.bounds,
                members: group
                    .members
                    .iter()
                    .map(|member| GraphViewNodeId::from_uuid(member.uuid()))
                    .collect(),
            })
            .collect(),
        notes: graph
            .notes
            .iter()
            .map(|note| GraphViewNoteSnapshot {
                id: GraphViewNoteId::from_uuid(note.id.uuid()),
                title: note.title.clone(),
                text: note.text.clone(),
                position: note.position,
                size: note.size,
            })
            .collect(),
    }
}

#[cfg(feature = "acacia-graph")]
fn graph_view_descriptor(key: &str) -> GraphViewDescriptorSnapshot {
    GraphViewDescriptorSnapshot {
        key: key.to_owned(),
        label: graph_view_label(key),
        color: None,
    }
}

#[cfg(feature = "acacia-graph")]
fn graph_view_label(key: &str) -> String {
    let leaf = key.rsplit(['.', '/', ':']).next().unwrap_or(key);
    let mut label = String::with_capacity(leaf.len());
    let mut uppercase_next = true;
    for character in leaf.chars() {
        if matches!(character, '_' | '-') {
            if !label.ends_with(' ') && !label.is_empty() {
                label.push(' ');
            }
            uppercase_next = true;
        } else if uppercase_next {
            label.extend(character.to_uppercase());
            uppercase_next = false;
        } else {
            label.push(character);
        }
    }
    if label.is_empty() {
        key.to_owned()
    } else {
        label
    }
}

#[cfg(feature = "acacia-graph")]
fn graph_view_category(key: &str) -> String {
    let mut parts = key.split(['.', '/', ':']).collect::<Vec<_>>();
    if parts.len() > 1 {
        parts.pop();
    }
    parts
        .last()
        .map_or_else(|| "Graph".to_owned(), |part| graph_view_label(part))
}

#[cfg(feature = "acacia-graph")]
fn graph_view_value_preview(value: &GraphValue) -> String {
    const MAX_PREVIEW_CHARS: usize = 256;
    let value = match value {
        GraphValue::Bool(value) => value.to_string(),
        GraphValue::I64(value) => value.to_string(),
        GraphValue::U64(value) => value.to_string(),
        GraphValue::F64(value) => value.to_string(),
        GraphValue::String(value) => value.clone(),
        GraphValue::Enum(value) => value.to_string(),
        GraphValue::Flags(values) => values
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", "),
        GraphValue::Vec2(value) => format!("{}, {}", value[0], value[1]),
        GraphValue::Vec3(value) => format!("{}, {}, {}", value[0], value[1], value[2]),
        GraphValue::Vec4(value) | GraphValue::Color(value) | GraphValue::Rect(value) => {
            format!("{}, {}, {}, {}", value[0], value[1], value[2], value[3])
        }
        GraphValue::Asset(value) => value.asset.to_string(),
        GraphValue::Graph(value) => value.to_string(),
        GraphValue::Node(value) => value.to_string(),
        GraphValue::Variable(value) => value.to_string(),
        GraphValue::List(value) => format!("{} values", value.values.len()),
        GraphValue::Map(value) => format!("{} entries", value.values.len()),
        GraphValue::Opaque(_) => "opaque value".to_owned(),
    };
    let mut chars = value.chars();
    let preview = chars.by_ref().take(MAX_PREVIEW_CHARS).collect::<String>();
    if chars.next().is_some() {
        format!("{preview}…")
    } else {
        preview
    }
}

#[cfg(feature = "acacia-graph")]
fn graph_compile_failure(
    source_path: &str,
    domain: &str,
    failure: GraphCompileFailure,
    context_diagnostics: &GraphDiagnostics,
) -> AssetRegistryError {
    let mut summaries = Vec::new();
    if !failure.diagnostics.is_empty() {
        summaries.push(graph_diagnostics_summary(&failure.diagnostics));
    }
    if !context_diagnostics.is_empty() {
        summaries.push(graph_diagnostics_summary(context_diagnostics));
    }
    let suffix = if summaries.is_empty() {
        String::new()
    } else {
        format!(" ({})", summaries.join("; "))
    };
    AssetRegistryError::Import(format!(
        "Graph compilation of '{source_path}' for domain '{domain}' failed: {}{suffix}",
        failure.message
    ))
}

#[cfg(feature = "acacia-graph")]
fn graph_diagnostics_summary(diagnostics: &GraphDiagnostics) -> String {
    diagnostics
        .iter()
        .map(|diagnostic| {
            let severity = match diagnostic.severity {
                DiagnosticSeverity::Info => "info",
                DiagnosticSeverity::Warning => "warning",
                DiagnosticSeverity::Error => "error",
            };
            format!("{severity} {}: {}", diagnostic.code, diagnostic.message)
        })
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(feature = "acacia-graph")]
fn validate_graph_compile_output(
    source_path: &str,
    output: &GraphCompileOutput,
) -> Result<(), AssetRegistryError> {
    validate_compiled_type_name(source_path, "primary", &output.type_name)?;
    let mut names = HashSet::new();
    for auxiliary in &output.auxiliary_outputs {
        if auxiliary.name.is_empty()
            || auxiliary.name == "."
            || auxiliary.name == ".."
            || auxiliary
                .name
                .chars()
                .any(|character| !(character.is_ascii_alphanumeric() || "._-".contains(character)))
        {
            return Err(AssetRegistryError::Import(format!(
                "Graph compiler output for '{source_path}' has unsafe auxiliary name '{}'",
                auxiliary.name
            )));
        }
        if !names.insert(auxiliary.name.clone()) {
            return Err(AssetRegistryError::Import(format!(
                "Graph compiler output for '{source_path}' repeats auxiliary name '{}'",
                auxiliary.name
            )));
        }
        validate_compiled_type_name(source_path, &auxiliary.name, &auxiliary.type_name)?;
    }
    Ok(())
}

#[cfg(feature = "acacia-graph")]
fn validate_compiled_type_name(
    source_path: &str,
    output_name: &str,
    type_name: &str,
) -> Result<(), AssetRegistryError> {
    if type_name.trim().is_empty() {
        return Err(AssetRegistryError::Import(format!(
            "Graph compiler output '{output_name}' for '{source_path}' has an empty runtime type"
        )));
    }
    if type_name == GRAPH_SOURCE_TYPE_NAME {
        return Err(AssetRegistryError::Import(format!(
            "Graph compiler output '{output_name}' for '{source_path}' cannot retain the authoring-only runtime type '{GRAPH_SOURCE_TYPE_NAME}'"
        )));
    }
    Ok(())
}

#[cfg(feature = "acacia-graph")]
struct PendingGraphArtifact {
    final_path: PathBuf,
    staged_path: PathBuf,
    backup_path: Option<PathBuf>,
    bytes: Vec<u8>,
    asset_id: AssetId,
    subasset: Option<String>,
    type_name: String,
}

#[cfg(feature = "acacia-graph")]
fn install_graph_outputs(
    ctx: &ImportContext,
    output: GraphCompileOutput,
    dependencies: Vec<AssetId>,
) -> Result<ImportResult, AssetRegistryError> {
    let primary_path = PathBuf::from(ctx.cache_path(ctx.asset_id));
    let parent = primary_path
        .parent()
        .ok_or_else(|| AssetRegistryError::Import("Graph cache path has no parent".to_owned()))?
        .to_path_buf();
    fs::create_dir_all(&parent)?;

    let nonce = uuid::Uuid::new_v4();
    let mut artifacts = Vec::with_capacity(1 + output.auxiliary_outputs.len());
    artifacts.push(PendingGraphArtifact {
        staged_path: graph_side_path(&primary_path, "stage", nonce, 0)?,
        final_path: primary_path,
        backup_path: None,
        bytes: output.bytes,
        asset_id: ctx.asset_id,
        subasset: None,
        type_name: output.type_name,
    });
    for (index, auxiliary) in output.auxiliary_outputs.into_iter().enumerate() {
        let fragment = format!("graph/{}", auxiliary.name);
        let asset_id = ctx.subasset_id(&fragment);
        // Cache artifacts are addressed by asset id, not by source fragment.
        // Keeping every Graph subasset at the standard `<id>.bin` location
        // makes development loading, packing, and hot-reload lookup use the
        // same path contract as all other imported assets.
        let final_path = PathBuf::from(ctx.cache_path(asset_id));
        artifacts.push(PendingGraphArtifact {
            staged_path: graph_side_path(&final_path, "stage", nonce, index + 1)?,
            final_path,
            backup_path: None,
            bytes: auxiliary.bytes,
            asset_id,
            subasset: Some(fragment),
            type_name: auxiliary.type_name,
        });
    }

    if let Err(error) = stage_graph_artifacts(&mut artifacts, nonce) {
        cleanup_graph_side_files(&artifacts);
        return Err(error);
    }
    if let Err(error) = commit_graph_artifacts(&artifacts, &parent) {
        rollback_graph_artifacts(&artifacts);
        cleanup_graph_side_files(&artifacts);
        return Err(error);
    }
    cleanup_graph_side_files(&artifacts);

    let outputs = artifacts
        .iter()
        .map(|artifact| ImportOutput {
            asset_id: artifact.asset_id,
            subasset: artifact.subasset.clone(),
            type_name: artifact.type_name.clone(),
            output_path: artifact.final_path.to_string_lossy().to_string(),
            output_hash: hash_bytes(&artifact.bytes),
            dependencies: dependencies.clone(),
        })
        .collect::<Vec<_>>();
    let primary = outputs
        .first()
        .expect("Graph compilation always has a primary output");
    Ok(ImportResult {
        output_path: primary.output_path.clone(),
        output_hash: primary.output_hash.clone(),
        dependencies,
        outputs,
    })
}

#[cfg(feature = "acacia-graph")]
fn graph_side_path(
    final_path: &Path,
    role: &str,
    nonce: uuid::Uuid,
    index: usize,
) -> Result<PathBuf, AssetRegistryError> {
    let parent = final_path.parent().ok_or_else(|| {
        AssetRegistryError::Import("Graph artifact path has no parent".to_owned())
    })?;
    let file_name = final_path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| AssetRegistryError::Import("Graph artifact name is not UTF-8".to_owned()))?;
    Ok(parent.join(format!(".{file_name}.graph-{role}-{nonce}-{index}")))
}

#[cfg(feature = "acacia-graph")]
fn stage_graph_artifacts(
    artifacts: &mut [PendingGraphArtifact],
    nonce: uuid::Uuid,
) -> Result<(), AssetRegistryError> {
    for (index, artifact) in artifacts.iter_mut().enumerate() {
        let mut staged = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&artifact.staged_path)?;
        staged.write_all(&artifact.bytes)?;
        staged.sync_all()?;

        if artifact.final_path.exists() {
            let backup = graph_side_path(&artifact.final_path, "backup", nonce, index)?;
            fs::copy(&artifact.final_path, &backup)?;
            File::open(&backup)?.sync_all()?;
            artifact.backup_path = Some(backup);
        }
    }
    Ok(())
}

#[cfg(feature = "acacia-graph")]
fn commit_graph_artifacts(
    artifacts: &[PendingGraphArtifact],
    parent: &Path,
) -> Result<(), AssetRegistryError> {
    for artifact in artifacts {
        fs::rename(&artifact.staged_path, &artifact.final_path)?;
    }
    // On Unix this persists the directory entries as well as the already
    // fsynced file contents. Platforms that cannot open directories simply
    // retain the atomic rename guarantee.
    if let Ok(directory) = File::open(parent) {
        directory.sync_all()?;
    }
    Ok(())
}

#[cfg(feature = "acacia-graph")]
fn rollback_graph_artifacts(artifacts: &[PendingGraphArtifact]) {
    for artifact in artifacts.iter().rev() {
        if let Some(backup) = &artifact.backup_path {
            if backup.exists() {
                let _ = fs::rename(backup, &artifact.final_path);
            }
        } else if !artifact.staged_path.exists() {
            let _ = fs::remove_file(&artifact.final_path);
        }
    }
}

#[cfg(feature = "acacia-graph")]
fn cleanup_graph_side_files(artifacts: &[PendingGraphArtifact]) {
    for artifact in artifacts {
        if artifact.staged_path.exists() {
            let _ = fs::remove_file(&artifact.staged_path);
        }
        if let Some(backup) = &artifact.backup_path {
            if backup.exists() {
                let _ = fs::remove_file(backup);
            }
        }
    }
}

fn copy_typed_acaciadata(
    ctx: &mut ImportContext,
    type_name: String,
) -> Result<ImportResult, AssetRegistryError> {
    let source = Path::new(&ctx.source_path);
    let output_path_str = ctx.cache_path(ctx.asset_id);
    let output_path = Path::new(&output_path_str).to_path_buf();
    if let Some(parent) = output_path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::copy(source, &output_path)?;
    let output_hash = hash_file(&output_path)?;
    Ok(ImportResult::single(
        ctx.asset_id,
        type_name,
        output_path.to_string_lossy().to_string(),
        output_hash,
        std::mem::take(&mut ctx.dependencies),
    ))
}

#[cfg(any(
    not(feature = "acacia-animation"),
    not(feature = "acacia-graph"),
    not(feature = "acacia-render2d")
))]
fn unsupported_typed_acaciadata(
    ctx: &ImportContext,
    type_name: &str,
    package: &str,
) -> Result<ImportResult, AssetRegistryError> {
    Err(AssetRegistryError::Import(format!(
        "{} requires engine package {package} to import {type_name}",
        ctx.source_path
    )))
}

#[cfg(feature = "acacia-render2d")]
fn import_animation_clip_2d(ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
    let text = fs::read_to_string(&ctx.source_path)?;
    let file: AnimationClip2DDocument = toml::from_str(&text).map_err(|err| {
        AssetRegistryError::Import(format!("failed to parse '{}': {err}", ctx.source_path))
    })?;
    if file.type_name != "AnimationClip2D" {
        return Err(AssetRegistryError::Import(format!(
            "{} type must be AnimationClip2D",
            ctx.source_path
        )));
    }
    if file.schema != ANIMATION_CLIP_2D_SCHEMA {
        return Err(AssetRegistryError::Import(format!(
            "{} schema must be {ANIMATION_CLIP_2D_SCHEMA}",
            ctx.source_path
        )));
    }
    if file.frames.is_empty() {
        return Err(AssetRegistryError::Import(format!(
            "{} contains no [[frames]] entries",
            ctx.source_path
        )));
    }
    if !(file.frame_duration.is_finite() && file.frame_duration > 0.0) {
        return Err(AssetRegistryError::Import(format!(
            "{} frame_duration must be finite and > 0",
            ctx.source_path
        )));
    }

    let mut frame_ids = Vec::with_capacity(file.frames.len());
    let mut frame_durations = Vec::with_capacity(file.frames.len());
    let mut has_custom_durations = false;
    for frame in &file.frames {
        let id = ctx.resolve_asset_reference(&frame.sprite).ok_or_else(|| {
            AssetRegistryError::Import(format!(
                "{} could not resolve frame reference '{}'",
                ctx.source_path, frame.sprite
            ))
        })?;
        ctx.dependencies.push(id);
        frame_ids.push(id);
        let duration = frame.duration.unwrap_or(file.frame_duration);
        if !(duration.is_finite() && duration > 0.0) {
            return Err(AssetRegistryError::Import(format!(
                "{} frame duration must be finite and > 0",
                ctx.source_path
            )));
        }
        if frame.duration.is_some() {
            has_custom_durations = true;
        }
        frame_durations.push(duration);
    }

    let stored = StoredAnimationClip2D {
        frames: frame_ids,
        frame_duration: file.frame_duration,
        frame_durations: has_custom_durations.then_some(frame_durations),
        loop_mode: file.loop_mode,
        direction: file.direction,
    };

    let toml_str = toml::to_string(&stored).map_err(|err| {
        AssetRegistryError::Import(format!("failed to serialize AnimationClip2D: {err}"))
    })?;
    let dependencies = std::mem::take(&mut ctx.dependencies);
    write_single_output(
        ctx,
        "AnimationClip2D",
        "sprite-anim",
        toml_str.as_bytes(),
        dependencies,
    )
}

#[cfg(feature = "acacia-animation")]
fn import_animation_clip_3d(ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
    let text = fs::read_to_string(&ctx.source_path)?;
    let file: AnimationClip3DDocument = toml::from_str(&text).map_err(|err| {
        AssetRegistryError::Import(format!("failed to parse '{}': {err}", ctx.source_path))
    })?;
    if file.type_name != "AnimationClip3D" {
        return Err(AssetRegistryError::Import(format!(
            "{} type must be AnimationClip3D",
            ctx.source_path
        )));
    }
    if file.schema != ANIMATION_CLIP_3D_SCHEMA {
        return Err(AssetRegistryError::Import(format!(
            "{} schema must be {ANIMATION_CLIP_3D_SCHEMA}",
            ctx.source_path
        )));
    }
    if !(file.duration.is_finite() && file.duration >= 0.0) {
        return Err(AssetRegistryError::Import(format!(
            "{} duration must be finite and >= 0",
            ctx.source_path
        )));
    }
    if !(file.sample_rate.is_finite() && file.sample_rate > 0.0) {
        return Err(AssetRegistryError::Import(format!(
            "{} sample_rate must be finite and > 0",
            ctx.source_path
        )));
    }

    let mut clip = acacia_animation::AnimationClip3D::new(
        file.skeleton.unwrap_or(AssetId::NIL),
        file.duration,
        file.sample_rate,
    );
    clip.loop_mode = file.loop_mode;
    for (index, track) in file.tracks.into_iter().enumerate() {
        let prefix = format!("tracks[{index}]");
        clip.tracks.push(BoneTrack {
            bone_index: track.bone_index,
            translations: animation_curve_vec3_from_document(
                track.translations,
                &format!("{prefix}.translations"),
                &ctx.source_path,
            )?,
            rotations: animation_curve_quat_from_document(
                track.rotations,
                &format!("{prefix}.rotations"),
                &ctx.source_path,
            )?,
            scales: animation_curve_vec3_from_document(
                track.scales,
                &format!("{prefix}.scales"),
                &ctx.source_path,
            )?,
        });
    }
    for (index, track) in file.morph_tracks.into_iter().enumerate() {
        let prefix = format!("morph_tracks[{index}]");
        if track.target_name.trim().is_empty() {
            return Err(AssetRegistryError::Import(format!(
                "{} {prefix}.target_name must not be empty",
                ctx.source_path
            )));
        }
        clip.morph_tracks.push(MorphTrack {
            target_name: track.target_name,
            weights: animation_curve_f32_from_document(
                track.weights,
                &format!("{prefix}.weights"),
                &ctx.source_path,
            )?,
        });
    }
    if let Some(root_motion) = file.root_motion {
        clip.root_motion = Some(RootMotionTrack {
            translations: animation_curve_vec3_from_document(
                root_motion.translations,
                "root_motion.translations",
                &ctx.source_path,
            )?,
            rotations: animation_curve_quat_from_document(
                root_motion.rotations,
                "root_motion.rotations",
                &ctx.source_path,
            )?,
        });
    }
    let bytes = bincode::serialize(&clip).map_err(|err| {
        AssetRegistryError::Import(format!("failed to encode AnimationClip3D: {err}"))
    })?;
    let dependencies = std::mem::take(&mut ctx.dependencies);
    write_single_output(ctx, "AnimationClip3D", "animclip", &bytes, dependencies)
}

#[cfg(any(feature = "acacia-animation", feature = "acacia-render2d"))]
fn write_single_output(
    ctx: &ImportContext,
    type_name: &str,
    extension: &str,
    bytes: &[u8],
    dependencies: Vec<AssetId>,
) -> Result<ImportResult, AssetRegistryError> {
    let cache_bin = ctx.cache_path(ctx.asset_id);
    let cache_bin_path = Path::new(&cache_bin);
    let cache_parent = cache_bin_path.parent().ok_or_else(|| {
        AssetRegistryError::Import("acaciadata cache path has no parent".to_string())
    })?;
    fs::create_dir_all(cache_parent)?;
    let output_path = cache_parent.join(format!("{}.{}", ctx.asset_id, extension));
    fs::write(&output_path, bytes)?;
    let output_hash = hash_bytes(bytes);
    Ok(ImportResult {
        output_path: output_path.to_string_lossy().to_string(),
        output_hash: output_hash.clone(),
        dependencies: dependencies.clone(),
        outputs: vec![ImportOutput {
            asset_id: ctx.asset_id,
            subasset: None,
            type_name: type_name.to_string(),
            output_path: output_path.to_string_lossy().to_string(),
            output_hash,
            dependencies,
        }],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "acacia-graph")]
    use acacia_graph::{
        descriptor, GraphAuxiliaryOutput, GraphCompiler, GraphDiagnostic, GraphDocument,
    };
    use tempfile::TempDir;

    #[cfg(feature = "acacia-graph")]
    const MINIMAL_GRAPH: &[u8] =
        include_bytes!("../../acacia-graph/tests/fixtures/minimal.acaciadata");

    #[cfg(feature = "acacia-graph")]
    struct FakeCompiler {
        version: &'static str,
        bytes: &'static [u8],
        failure: bool,
        authoring_type: bool,
    }

    #[cfg(feature = "acacia-graph")]
    impl GraphCompiler for FakeCompiler {
        fn domain(&self) -> acacia_graph::DescriptorRef {
            descriptor("acacia.test").unwrap()
        }

        fn version(&self) -> &'static str {
            self.version
        }

        fn compile(
            &self,
            _graph: &GraphDocument,
            _context: &mut GraphCompileContext<'_>,
        ) -> Result<GraphCompileOutput, GraphCompileFailure> {
            if self.failure {
                let mut failure = GraphCompileFailure::new("intentional test failure");
                failure.diagnostics.push(GraphDiagnostic::error(
                    "test.failure",
                    "the previous artifact must survive",
                ));
                return Err(failure);
            }
            let mut output = GraphCompileOutput::new(
                if self.authoring_type {
                    "Graph"
                } else {
                    "Shader"
                },
                self.bytes.to_vec(),
            );
            output.auxiliary_outputs.push(GraphAuxiliaryOutput {
                name: "reflection".to_owned(),
                type_name: "ShaderReflection".to_owned(),
                bytes: b"reflection".to_vec(),
            });
            Ok(output)
        }
    }

    #[cfg(feature = "acacia-graph")]
    fn compiler_registry(compiler: FakeCompiler) -> GraphCompilerRegistry {
        let mut registry = GraphCompilerRegistry::new();
        registry.register(Arc::new(compiler)).unwrap();
        registry
    }

    #[cfg(feature = "acacia-graph")]
    fn graph_context(temp: &TempDir) -> ImportContext {
        let source = temp.path().join("material.acaciadata");
        fs::write(&source, MINIMAL_GRAPH).unwrap();
        ImportContext::new(
            AssetId::from_stable_name("asset://test/material"),
            source.to_string_lossy(),
            temp.path().join("cache").to_string_lossy(),
        )
    }

    #[test]
    #[cfg(feature = "acacia-graph")]
    fn graph_is_reserved_even_without_a_domain_compiler() {
        let temp = TempDir::new().unwrap();
        let mut context = graph_context(&temp);
        let importer = AcaciaDataImporter::default();

        let error = importer
            .import(&mut context)
            .err()
            .expect("Graph import must fail without a compiler")
            .to_string();
        assert!(error.contains("no Graph compiler is registered"), "{error}");
        assert!(!Path::new(&context.cache_path(context.asset_id)).exists());
    }

    #[test]
    #[cfg(feature = "acacia-graph")]
    fn graph_compiler_output_is_installed_as_domain_runtime_assets() {
        let temp = TempDir::new().unwrap();
        let mut context = graph_context(&temp);
        let importer = AcaciaDataImporter::with_graph_compilers(compiler_registry(FakeCompiler {
            version: "fake-1",
            bytes: b"compiled-wgsl",
            failure: false,
            authoring_type: false,
        }));

        let result = importer.import(&mut context).unwrap();
        assert_eq!(result.outputs.len(), 3);
        assert_eq!(result.outputs[0].type_name, "Shader");
        assert_eq!(
            fs::read(&result.outputs[0].output_path).unwrap(),
            b"compiled-wgsl"
        );
        assert_eq!(result.outputs[1].type_name, "ShaderReflection");
        assert_eq!(
            result.outputs[1].subasset.as_deref(),
            Some("graph/reflection")
        );
        assert_eq!(
            fs::read(&result.outputs[1].output_path).unwrap(),
            b"reflection"
        );
        assert_eq!(result.outputs[2].type_name, "GraphView");
        assert_eq!(result.outputs[2].subasset.as_deref(), Some("graph/view"));
        let view_bytes = fs::read(&result.outputs[2].output_path).unwrap();
        let view = acacia_graph_view::decode_graph_view_asset(&view_bytes).unwrap();
        assert_eq!(view.domain().key(), "acacia.test");
    }

    #[test]
    #[cfg(feature = "acacia-graph")]
    fn graph_fingerprint_includes_selected_domain_compiler_version() {
        let temp = TempDir::new().unwrap();
        let context = graph_context(&temp);
        let source = Path::new(&context.source_path);
        let one = AcaciaDataImporter::with_graph_compilers(compiler_registry(FakeCompiler {
            version: "fake-1",
            bytes: b"one",
            failure: false,
            authoring_type: false,
        }));
        let two = AcaciaDataImporter::with_graph_compilers(compiler_registry(FakeCompiler {
            version: "fake-2",
            bytes: b"two",
            failure: false,
            authoring_type: false,
        }));

        let one_salt = one.fingerprint_salt(source).unwrap();
        let two_salt = two.fingerprint_salt(source).unwrap();
        assert!(one_salt.contains("domain:acacia.test"));
        assert!(one_salt.contains("compiler:fake-1"));
        assert_ne!(one_salt, two_salt);
    }

    #[test]
    #[cfg(feature = "acacia-graph")]
    fn failed_recompile_preserves_the_exact_last_good_primary_artifact() {
        let temp = TempDir::new().unwrap();
        let mut context = graph_context(&temp);
        let good = AcaciaDataImporter::with_graph_compilers(compiler_registry(FakeCompiler {
            version: "good",
            bytes: b"last-good",
            failure: false,
            authoring_type: false,
        }));
        let result = good.import(&mut context).unwrap();
        let primary_path = result.outputs[0].output_path.clone();

        let failing = AcaciaDataImporter::with_graph_compilers(compiler_registry(FakeCompiler {
            version: "bad",
            bytes: b"must-not-land",
            failure: true,
            authoring_type: false,
        }));
        let error = failing
            .import(&mut context)
            .err()
            .expect("fake compiler must fail")
            .to_string();
        assert!(error.contains("intentional test failure"));
        assert_eq!(fs::read(primary_path).unwrap(), b"last-good");
    }

    #[test]
    #[cfg(feature = "acacia-graph")]
    fn compiler_cannot_publish_graph_as_a_runtime_type() {
        let temp = TempDir::new().unwrap();
        let mut context = graph_context(&temp);
        let primary_path = context.cache_path(context.asset_id);
        fs::create_dir_all(Path::new(&primary_path).parent().unwrap()).unwrap();
        fs::write(&primary_path, b"existing").unwrap();
        let importer = AcaciaDataImporter::with_graph_compilers(compiler_registry(FakeCompiler {
            version: "invalid",
            bytes: b"authored-topology",
            failure: false,
            authoring_type: true,
        }));

        let error = importer
            .import(&mut context)
            .err()
            .expect("Graph runtime type must be rejected")
            .to_string();
        assert!(
            error.contains("authoring-only runtime type 'Graph'"),
            "{error}"
        );
        assert_eq!(fs::read(primary_path).unwrap(), b"existing");
    }

    #[test]
    #[cfg(feature = "acacia-graph")]
    fn wrong_graph_schema_never_falls_through_to_copy() {
        let temp = TempDir::new().unwrap();
        let mut context = graph_context(&temp);
        let invalid = String::from_utf8(MINIMAL_GRAPH.to_vec())
            .unwrap()
            .replace("acacia.graph.v1", "acacia.graph.v999");
        fs::write(&context.source_path, invalid).unwrap();
        let importer = AcaciaDataImporter::default();

        let error = importer
            .import(&mut context)
            .err()
            .expect("wrong Graph schema must fail")
            .to_string();
        assert!(
            error.contains("schema must be 'acacia.graph.v1'"),
            "{error}"
        );
        assert!(!Path::new(&context.cache_path(context.asset_id)).exists());
    }

    #[test]
    fn unknown_non_graph_type_keeps_copy_through_compatibility() {
        let temp = TempDir::new().unwrap();
        let source = temp.path().join("custom.acaciadata");
        let bytes = b"type = \"VendorData\"\nanswer = 42\n";
        fs::write(&source, bytes).unwrap();
        let mut context = ImportContext::new(
            AssetId::new(),
            source.to_string_lossy(),
            temp.path().join("cache").to_string_lossy(),
        );

        let result = AcaciaDataImporter::default().import(&mut context).unwrap();
        assert_eq!(result.outputs[0].type_name, "VendorData");
        assert_eq!(fs::read(&result.output_path).unwrap(), bytes);
    }

    #[test]
    #[cfg(not(feature = "acacia-graph"))]
    fn graph_remains_reserved_when_package_support_is_not_compiled() {
        let temp = TempDir::new().unwrap();
        let source = temp.path().join("graph.acaciadata");
        fs::write(&source, b"type = \"Graph\"\nschema = \"acacia.graph.v1\"\n").unwrap();
        let mut context = ImportContext::new(
            AssetId::new(),
            source.to_string_lossy(),
            temp.path().join("cache").to_string_lossy(),
        );

        let error = AcaciaDataImporter::default()
            .import(&mut context)
            .err()
            .expect("Graph source must never copy through")
            .to_string();
        assert!(error.contains("requires engine package acacia-graph"));
        assert!(!Path::new(&context.cache_path(context.asset_id)).exists());
    }

    #[test]
    fn graph_handler_reservation_cannot_be_replaced() {
        struct OtherGraphHandler;
        impl AcaciaDataHandler for OtherGraphHandler {
            fn type_name(&self) -> &'static str {
                "Graph"
            }

            fn import(&self, _ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
                unreachable!()
            }
        }

        let mut importer = AcaciaDataImporter::default();
        assert_eq!(
            importer.register_handler(Arc::new(OtherGraphHandler)),
            Err(AcaciaDataHandlerRegistryError::Conflict("Graph".to_owned()))
        );
    }
}
