use acacia_app::App;
use acacia_core::AlphaMode;
use acacia_core::AssetId;
use acacia_graph::{
    DescriptorRef, EdgeId, GraphAssetResolveError, GraphAssetResolver, GraphCompileContext, GraphCompiler,
    GraphDocument, GraphEdge, GraphEndpoint, GraphId, GraphTargetProfile, GraphValue, descriptor,
};
use acacia_image::Texture;
use acacia_loader::Handle;
use acacia_material::ShaderGraphCompiler;
use acacia_render::material::MaterialShaderDescriptor;
use acacia_shader::{
    SHADER_GRAPH_DOMAIN_VERSION, ShaderGraphDescriptorKeys as Keys, shader_graph_domain, shader_graph_node_kinds,
};
use serde_json::json;

use crate::material_authoring::{load_material, surface};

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

/// What a graph publishes, its material shader and the surface provider that
/// draws it, with the surface state and the images its material takes.
pub struct BakedGraph {
    pub descriptor: MaterialShaderDescriptor,
    wgsl: String,
    alpha_mode: AlphaMode,
    pub double_sided: bool,
    pub properties: serde_json::Value,
    textures: Vec<Handle<Texture>>,
}

/// Compile `document` as the importer compiles it, for a material in
/// `alpha_mode`.
pub fn bake_graph(document: &GraphDocument, alpha_mode: AlphaMode) -> BakedGraph {
    bake_graph_with_textures(document, alpha_mode, Vec::new())
}

/// [`bake_graph`], for a graph whose texture parameters default to
/// `textures`.
pub fn bake_graph_with_textures(
    document: &GraphDocument,
    alpha_mode: AlphaMode,
    textures: Vec<Handle<Texture>>,
) -> BakedGraph {
    let target = GraphTargetProfile::default();
    let mut resolver = SameAsset;
    let mut context = GraphCompileContext::new(&target, &mut resolver).with_source_asset(AssetId::new());
    let output = ShaderGraphCompiler::new()
        .compile(document, &mut context)
        .unwrap_or_else(|failure| panic!("the graph compiles: {failure:?}"));
    let material = &output.auxiliary_outputs[0];
    assert_eq!(material.type_name, "acacia.material.materialshader");
    let descriptor = acacia_binary::from_value(acacia_binary::binary_value::decode(&material.bytes).unwrap()).unwrap();
    BakedGraph {
        descriptor,
        wgsl: String::from_utf8(output.bytes).unwrap(),
        alpha_mode,
        double_sided: false,
        properties: json!({}),
        textures,
    }
}

impl BakedGraph {
    /// Load the graph's baked material into the app and return its asset ID.
    pub fn load(&self, app: &mut App) -> AssetId {
        load_material(
            app,
            &self.descriptor,
            json!({
                "surface": surface(self.alpha_mode, self.double_sided),
                "properties": self.properties,
            }),
            self.wgsl.clone(),
            &self.textures,
        )
    }
}
