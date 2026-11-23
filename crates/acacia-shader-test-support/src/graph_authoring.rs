use std::{collections::HashMap, sync::Arc};

use acacia_app::App;
use acacia_core::AlphaMode;
use acacia_core::AssetId;
use acacia_gpu::GpuDevice;
use acacia_graph::{
    DescriptorRef, EdgeId, GraphAssetResolveError, GraphAssetResolver, GraphCompileContext, GraphCompiler,
    GraphDocument, GraphEdge, GraphEndpoint, GraphId, GraphTargetProfile, GraphValue, descriptor,
};
use acacia_image::Texture;
use acacia_loader::Handle;
use acacia_material::{PendingShaderGraphMaterial, ShaderGraphMaterial};
use acacia_shader::{
    SHADER_GRAPH_DOMAIN_VERSION, ShaderGraphCompiler, ShaderGraphDescriptorKeys as Keys, ShaderGraphReflection,
    ShaderLibrary, ShaderVariantCache, shader_graph_domain, shader_graph_node_kinds,
};
use acacia_shader_aot::{ProjectShaderSource, build_player_shader_library};

use crate::shader_backend;

const ALBEDO: usize = 0;
const EMISSION: usize = 4;
const ALPHA: usize = 6;
const UNLIT_COLOR: usize = 0;
const UNLIT_ALPHA: usize = 1;

struct SameAsset;

impl GraphAssetResolver for SameAsset {
    fn resolve(
        &mut self,
        asset: AssetId,
        _expected: Option<&DescriptorRef>,
    ) -> Result<AssetId, GraphAssetResolveError> {
        Ok(asset)
    }
}

/// A graph whose `output` node takes each of `inputs`, by the order the input
/// has on it, from a constant.
pub fn graph_of(output: &str, inputs: &[(usize, GraphValue)]) -> GraphDocument {
    let kinds = shader_graph_node_kinds();
    let kind = |key: &str| {
        kinds
            .iter()
            .find(|kind| kind.reference.key.as_str() == key)
            .expect("the node kind is in the palette")
    };
    let output = kind(output)
        .instantiate([640.0, 0.0], None)
        .expect("a top-level shader node");
    let mut document = GraphDocument::new(GraphId::new(), shader_graph_domain(), SHADER_GRAPH_DOMAIN_VERSION);
    for (row, (input, value)) in inputs.iter().enumerate() {
        let constant = match value {
            GraphValue::F64(_) => Keys::NODE_CONSTANT_FLOAT,
            GraphValue::Color(_) => Keys::NODE_CONSTANT_COLOR,
            other => panic!("no constant holds {other:?}"),
        };
        let mut constant = kind(constant)
            .instantiate([0.0, 120.0 * row as f32], None)
            .expect("a top-level shader node");
        constant
            .properties
            .insert(descriptor(Keys::PROPERTY_VALUE).unwrap().key, value.clone());
        document.edges.push(GraphEdge {
            id: EdgeId::new(),
            kind: descriptor(Keys::EDGE_VALUE).unwrap(),
            from: GraphEndpoint {
                node: constant.id,
                port: Some(constant.ports[0].id),
            },
            to: GraphEndpoint {
                node: output.id,
                port: Some(output.ports[*input].id),
            },
            order: None,
            properties: Default::default(),
            extensions: Default::default(),
        });
        document.nodes.push(constant);
    }
    document.nodes.push(output);
    document
}

pub fn color([r, g, b]: [f32; 3]) -> GraphValue {
    GraphValue::Color([f64::from(r), f64::from(g), f64::from(b), 1.0])
}

/// The graph of a black emissive PBR surface, at `alpha`.
pub fn glowing_blue_graph(alpha: f64, pre_exposure: f32) -> GraphDocument {
    graph_of(
        Keys::NODE_OUTPUT_PBR,
        &[
            (ALBEDO, color([0.0, 0.0, 0.0])),
            (EMISSION, color([0.0, 0.0, 1.0 / pre_exposure])),
            (ALPHA, GraphValue::F64(alpha)),
        ],
    )
}

/// The graph of a blue unlit surface, at `alpha`.
pub fn unlit_blue_graph(alpha: f64) -> GraphDocument {
    graph_of(
        Keys::NODE_OUTPUT_UNLIT,
        &[
            (UNLIT_COLOR, color([0.0, 0.0, 1.0])),
            (UNLIT_ALPHA, GraphValue::F64(alpha)),
        ],
    )
}

/// A graph's material and the library holding its shader.
pub struct BakedGraph {
    pub material: ShaderGraphMaterial,
    shaders: ShaderLibrary,
}

/// Compile `document` and bake its shader as a project build bakes it.
pub fn bake_graph(gpu: &GpuDevice, document: &GraphDocument, alpha_mode: AlphaMode) -> BakedGraph {
    bake_graph_with_textures(gpu, document, alpha_mode, HashMap::new())
}

pub fn bake_graph_with_textures(
    gpu: &GpuDevice,
    document: &GraphDocument,
    alpha_mode: AlphaMode,
    textures: HashMap<String, Handle<Texture>>,
) -> BakedGraph {
    let target = GraphTargetProfile::default();
    let mut resolver = SameAsset;
    let mut context = GraphCompileContext::new(&target, &mut resolver);
    let output = ShaderGraphCompiler::new()
        .compile(document, &mut context)
        .unwrap_or_else(|failure| panic!("the graph compiles: {failure:?}"));
    let reflection = ShaderGraphReflection::decode(&output.auxiliary_outputs[0].bytes).unwrap();
    let graph_asset = AssetId::new();
    let material = ShaderGraphMaterial::pending(
        graph_asset,
        alpha_mode,
        false,
        PendingShaderGraphMaterial {
            properties: HashMap::new(),
            textures: HashMap::new(),
        },
    )
    .resolve(Arc::new(reflection), textures)
    .unwrap();
    let source = ProjectShaderSource {
        surface: None,
        library_key: material.shader_key().shader,
        virtual_path: format!("assets/graphs/{graph_asset}.wgsl"),
        source: String::from_utf8(output.bytes).unwrap(),
    };
    let (shaders, _) = build_player_shader_library(
        &[],
        std::slice::from_ref(&source),
        &[],
        &[shader_backend(gpu)],
        None,
        &|| false,
    )
    .unwrap_or_else(|error| panic!("the graph's shader bakes: {error}"));
    BakedGraph { material, shaders }
}

impl BakedGraph {
    /// Add the graph's shader to the ones `app` has, as a project build packs
    /// them together.
    pub fn install(&self, app: &mut App) {
        let library = {
            let shaders = app.world.resource::<ShaderVariantCache>();
            ShaderLibrary::from_packages(
                shaders
                    .library()
                    .iter()
                    .chain(self.shaders.iter())
                    .map(|(key, package)| (key.clone(), package.clone())),
            )
            .unwrap()
        };
        app.world.insert_resource(ShaderVariantCache::new(Arc::new(library)));
    }
}
