//! Build-time compiler from authored Shader Graph documents to WGSL. The
//! adapter that publishes the result as assets lives above this crate.

mod compiler;
mod domain;
mod lowering;
mod subgraphs;

use acacia_graph::{DescriptorRef, GraphCompileError, GraphDiagnostic, GraphDiagnostics, descriptor};

pub use compiler::{CompiledShaderGraph, compile_shader_graph, compile_shader_subgraph};
pub use domain::{shader_graph_node_is_polymorphic, shader_graph_node_kinds, shader_graph_port_is_polymorphic};
pub use subgraphs::{
    ShaderSubgraphDefault, ShaderSubgraphInterface, ShaderSubgraphPort, ShaderSubgraphPortType,
    shader_graph_is_subgraph,
};

/// Canonical descriptor key for Shader Graph source documents.
pub const SHADER_GRAPH_DOMAIN_KEY: &str = "acacia.shader";
/// Version of the authored Shader Graph domain understood by this adapter.
pub const SHADER_GRAPH_DOMAIN_VERSION: u32 = 0;
/// Stable compiler implementation version used by graph compiler registries.
pub const SHADER_GRAPH_COMPILER_VERSION: &str = "shader-graph-subgraphs";

/// Stable descriptor keys used by the Shader Graph authoring domain.
pub struct ShaderGraphDescriptorKeys;

impl ShaderGraphDescriptorKeys {
    /// Texture2D variable extension: "srgb" (default) or "linear".
    pub const TEXTURE_COLOR_SPACE: &'static str = "acacia.shader.texture.color_space";

    pub const DEFAULT_UV0: &'static str = "acacia.shader.default.uv0";

    pub const EDGE_VALUE: &'static str = "acacia.shader.edge.value";

    pub const TYPE_FLOAT: &'static str = "acacia.shader.type.float";
    pub const TYPE_VEC2: &'static str = "acacia.shader.type.vec2";
    pub const TYPE_VEC3: &'static str = "acacia.shader.type.vec3";
    pub const TYPE_VEC4: &'static str = "acacia.shader.type.vec4";
    pub const TYPE_COLOR: &'static str = "acacia.shader.type.color";
    pub const TYPE_INT: &'static str = "acacia.shader.type.int";
    pub const TYPE_UINT: &'static str = "acacia.shader.type.uint";
    pub const TYPE_BOOL: &'static str = "acacia.shader.type.bool";
    pub const TYPE_TEXTURE_2D: &'static str = "acacia.shader.type.texture_2d";

    pub const NODE_CONSTANT_FLOAT: &'static str = "acacia.shader.node.constant.float";
    pub const NODE_CONSTANT_VEC2: &'static str = "acacia.shader.node.constant.vec2";
    pub const NODE_CONSTANT_VEC3: &'static str = "acacia.shader.node.constant.vec3";
    pub const NODE_CONSTANT_VEC4: &'static str = "acacia.shader.node.constant.vec4";
    pub const NODE_CONSTANT_COLOR: &'static str = "acacia.shader.node.constant.color";
    pub const NODE_PARAMETER: &'static str = "acacia.shader.node.parameter";
    pub const NODE_ADD: &'static str = "acacia.shader.node.add";
    pub const NODE_SUBTRACT: &'static str = "acacia.shader.node.subtract";
    pub const NODE_MULTIPLY: &'static str = "acacia.shader.node.multiply";
    pub const NODE_DIVIDE: &'static str = "acacia.shader.node.divide";
    pub const NODE_POWER: &'static str = "acacia.shader.node.math.power";
    pub const NODE_MIN: &'static str = "acacia.shader.node.math.min";
    pub const NODE_MAX: &'static str = "acacia.shader.node.math.max";
    pub const NODE_STEP: &'static str = "acacia.shader.node.math.step";
    pub const NODE_ATAN2: &'static str = "acacia.shader.node.math.atan2";
    pub const NODE_SQRT: &'static str = "acacia.shader.node.math.sqrt";
    pub const NODE_ABS: &'static str = "acacia.shader.node.math.abs";
    pub const NODE_NEGATE: &'static str = "acacia.shader.node.math.negate";
    pub const NODE_ONE_MINUS: &'static str = "acacia.shader.node.math.one_minus";
    pub const NODE_SATURATE: &'static str = "acacia.shader.node.math.saturate";
    pub const NODE_SIN: &'static str = "acacia.shader.node.math.sin";
    pub const NODE_COS: &'static str = "acacia.shader.node.math.cos";
    pub const NODE_TAN: &'static str = "acacia.shader.node.math.tan";
    pub const NODE_ASIN: &'static str = "acacia.shader.node.math.asin";
    pub const NODE_ACOS: &'static str = "acacia.shader.node.math.acos";
    pub const NODE_LERP: &'static str = "acacia.shader.node.math.lerp";
    pub const NODE_CLAMP: &'static str = "acacia.shader.node.math.clamp";
    pub const NODE_SMOOTH_STEP: &'static str = "acacia.shader.node.math.smooth_step";
    pub const NODE_BRANCH: &'static str = "acacia.shader.node.logic.branch";
    pub const NODE_DOT: &'static str = "acacia.shader.node.vector.dot";
    pub const NODE_CROSS: &'static str = "acacia.shader.node.vector.cross";
    pub const NODE_NORMALIZE: &'static str = "acacia.shader.node.vector.normalize";
    pub const NODE_LENGTH: &'static str = "acacia.shader.node.vector.length";
    pub const NODE_DISTANCE: &'static str = "acacia.shader.node.vector.distance";
    pub const NODE_REFLECT: &'static str = "acacia.shader.node.vector.reflect";
    pub const NODE_NORMAL_UNPACK: &'static str = "acacia.shader.node.normal.unpack";
    pub const NODE_NORMAL_STRENGTH: &'static str = "acacia.shader.node.normal.strength";
    pub const NODE_NORMAL_BLEND: &'static str = "acacia.shader.node.normal.blend";
    pub const NODE_TANGENT_TO_WORLD: &'static str = "acacia.shader.node.normal.tangent_to_world";
    pub const NODE_SPLIT: &'static str = "acacia.shader.node.channel.split";
    pub const NODE_COMBINE: &'static str = "acacia.shader.node.channel.combine";
    pub const NODE_SWIZZLE: &'static str = "acacia.shader.node.channel.swizzle";
    pub const NODE_SCREEN_POSITION: &'static str = "acacia.shader.node.screen_position";
    pub const NODE_CAMERA_POSITION: &'static str = "acacia.shader.node.camera_position";
    pub const NODE_WORLD_POSITION: &'static str = "acacia.shader.node.world_position";
    pub const NODE_VIEW_DIRECTION: &'static str = "acacia.shader.node.view_direction";
    pub const NODE_NORMAL_DIRECTION: &'static str = "acacia.shader.node.normal_direction";
    pub const NODE_VERTEX_COLOR: &'static str = "acacia.shader.node.vertex_color";
    pub const NODE_VERTEX_UV: &'static str = "acacia.shader.node.vertex_uv";
    pub const NODE_SAMPLE_TEXTURE_2D_LOD: &'static str = "acacia.shader.node.sample_texture_2d_lod";
    pub const NODE_SAMPLE_TEXTURE_2D_GRADIENT: &'static str = "acacia.shader.node.sample_texture_2d_gradient";
    pub const NODE_SAMPLE_TEXTURE_2D_BIAS: &'static str = "acacia.shader.node.sample_texture_2d_bias";
    pub const NODE_SAMPLE_TEXTURE_2D: &'static str = "acacia.shader.node.sample_texture_2d";
    pub const NODE_NOISE_SIMPLEX: &'static str = "acacia.shader.node.noise.simplex";
    pub const NODE_NOISE_VALUE: &'static str = "acacia.shader.node.noise.value";
    pub const NODE_NOISE_VORONOI: &'static str = "acacia.shader.node.noise.voronoi";
    pub const NODE_SHAPE_CIRCLE: &'static str = "acacia.shader.node.shape.circle";
    pub const NODE_SHAPE_RECT: &'static str = "acacia.shader.node.shape.rect";
    pub const NODE_SHAPE_ROUNDED_RECT: &'static str = "acacia.shader.node.shape.rounded_rect";
    pub const NODE_SHAPE_POLYGON: &'static str = "acacia.shader.node.shape.polygon";
    pub const NODE_TILING_OFFSET: &'static str = "acacia.shader.node.uv.tiling_offset";
    pub const NODE_ROTATE: &'static str = "acacia.shader.node.uv.rotate";
    pub const NODE_NOISE_PERLIN: &'static str = "acacia.shader.node.noise.perlin";
    pub const NODE_CHECKERBOARD: &'static str = "acacia.shader.node.noise.checkerboard";
    pub const NODE_POLAR: &'static str = "acacia.shader.node.uv.polar";
    pub const NODE_SPHERIZE: &'static str = "acacia.shader.node.uv.spherize";
    pub const NODE_FLIPBOOK: &'static str = "acacia.shader.node.uv.flipbook";
    pub const NODE_REMAP: &'static str = "acacia.shader.node.math.remap";
    pub const NODE_REFRACT: &'static str = "acacia.shader.node.math.refract";
    pub const NODE_COLOR_SPACE_CONVERSION: &'static str = "acacia.shader.node.color.space_conversion";
    pub const NODE_GRADIENT: &'static str = "acacia.shader.node.texture.gradient";
    pub const NODE_TEXTURE_SIZE: &'static str = "acacia.shader.node.texture.size";
    pub const NODE_CUSTOM_FUNCTION: &'static str = "acacia.shader.node.custom_function";
    pub const NODE_OUTPUT_UNLIT: &'static str = "acacia.shader.node.output.unlit";
    pub const NODE_OUTPUT_PBR: &'static str = "acacia.shader.node.output.pbr";
    /// The output of a subgraph: one input port per interface output.
    pub const NODE_OUTPUT_SUBGRAPH: &'static str = "acacia.shader.node.output.subgraph";
    /// Reads one of a subgraph's interface inputs, which are its Input
    /// variables.
    pub const NODE_SUBGRAPH_INPUT: &'static str = "acacia.shader.node.subgraph.input";
    /// Uses the subgraph its asset property names, with one port per
    /// interface input and output.
    pub const NODE_SUBGRAPH: &'static str = "acacia.shader.node.subgraph";

    pub const PROPERTY_FUNCTION_BODY: &'static str = "acacia.shader.property.function_body";
    pub const PROPERTY_SUBGRAPH: &'static str = "acacia.shader.property.subgraph";
    /// Prefix of a Subgraph node's input ports, followed by `.` and the
    /// interface input's name.
    pub const PORT_SUBGRAPH_INPUT_PREFIX: &'static str = "acacia.shader.port.subgraph.input";
    /// Prefix of a Subgraph node's output ports and of a Subgraph Output
    /// node's input ports, followed by `.` and the interface output's name.
    pub const PORT_SUBGRAPH_OUTPUT_PREFIX: &'static str = "acacia.shader.port.subgraph.output";
    pub const PORT_SUBGRAPH_INPUT_VALUE: &'static str = "acacia.shader.port.subgraph_input.value";
    pub const PORT_CUSTOM_INPUT_PREFIX: &'static str = "acacia.shader.port.custom.input";
    pub const PORT_CUSTOM_INPUT_A: &'static str = "acacia.shader.port.custom.input.a";
    pub const PROPERTY_VALUE: &'static str = "acacia.shader.property.value";
    pub const PROPERTY_VARIABLE: &'static str = "acacia.shader.property.variable";
    pub const PROPERTY_MASK: &'static str = "acacia.shader.property.mask";
    pub const PROPERTY_MODE: &'static str = "acacia.shader.property.mode";

    pub const PORT_CONSTANT_FLOAT_VALUE: &'static str = "acacia.shader.port.constant.float.value";
    pub const PORT_CONSTANT_VEC2_VALUE: &'static str = "acacia.shader.port.constant.vec2.value";
    pub const PORT_CONSTANT_VEC3_VALUE: &'static str = "acacia.shader.port.constant.vec3.value";
    pub const PORT_CONSTANT_VEC4_VALUE: &'static str = "acacia.shader.port.constant.vec4.value";
    pub const PORT_CONSTANT_COLOR_VALUE: &'static str = "acacia.shader.port.constant.color.value";
    pub const PORT_PARAMETER_VALUE: &'static str = "acacia.shader.port.parameter.value";
    pub const PORT_ARITHMETIC_A: &'static str = "acacia.shader.port.arithmetic.a";
    pub const PORT_ARITHMETIC_B: &'static str = "acacia.shader.port.arithmetic.b";
    pub const PORT_ARITHMETIC_RESULT: &'static str = "acacia.shader.port.arithmetic.result";
    pub const PORT_VERTEX_UV_VALUE: &'static str = "acacia.shader.port.vertex_uv.value";
    pub const PORT_SAMPLE_TEXTURE: &'static str = "acacia.shader.port.sample.texture";
    pub const PORT_SAMPLE_UV: &'static str = "acacia.shader.port.sample.uv";
    pub const PORT_SAMPLE_COLOR: &'static str = "acacia.shader.port.sample.color";
    pub const PORT_INPUT_0: &'static str = "acacia.shader.port.input.0";
    pub const PORT_INPUT_1: &'static str = "acacia.shader.port.input.1";
    pub const PORT_INPUT_2: &'static str = "acacia.shader.port.input.2";
    pub const PORT_INPUT_3: &'static str = "acacia.shader.port.input.3";
    pub const PORT_INPUT_4: &'static str = "acacia.shader.port.input.4";
    pub const PORT_SPLIT_R: &'static str = "acacia.shader.port.split.r";
    pub const PORT_SPLIT_G: &'static str = "acacia.shader.port.split.g";
    pub const PORT_SPLIT_B: &'static str = "acacia.shader.port.split.b";
    pub const PORT_SPLIT_A: &'static str = "acacia.shader.port.split.a";
    pub const PORT_OUTPUT: &'static str = "acacia.shader.port.output";
    pub const PORT_UNLIT_COLOR: &'static str = "acacia.shader.port.unlit.color";
    pub const PORT_UNLIT_ALPHA: &'static str = "acacia.shader.port.unlit.alpha";
    pub const PORT_PBR_ALBEDO: &'static str = "acacia.shader.port.pbr.albedo";
    pub const PORT_PBR_NORMAL: &'static str = "acacia.shader.port.pbr.normal";
    pub const PORT_PBR_METALLIC: &'static str = "acacia.shader.port.pbr.metallic";
    pub const PORT_PBR_ROUGHNESS: &'static str = "acacia.shader.port.pbr.roughness";
    pub const PORT_PBR_EMISSION: &'static str = "acacia.shader.port.pbr.emission";
    pub const PORT_PBR_AO: &'static str = "acacia.shader.port.pbr.ao";
    pub const PORT_PBR_ALPHA: &'static str = "acacia.shader.port.pbr.alpha";
    pub const PORT_PBR_CLEARCOAT_FACTOR: &'static str = "acacia.shader.port.pbr.clearcoat.factor";
    pub const PORT_PBR_CLEARCOAT_ROUGHNESS: &'static str = "acacia.shader.port.pbr.clearcoat.roughness";
    pub const PORT_PBR_CLEARCOAT_NORMAL: &'static str = "acacia.shader.port.pbr.clearcoat.normal";
    pub const PORT_PBR_SHEEN_COLOR: &'static str = "acacia.shader.port.pbr.sheen.color";
    pub const PORT_PBR_SHEEN_ROUGHNESS: &'static str = "acacia.shader.port.pbr.sheen.roughness";
    pub const PORT_PBR_SPECULAR_FACTOR: &'static str = "acacia.shader.port.pbr.specular.factor";
    pub const PORT_PBR_SPECULAR_COLOR: &'static str = "acacia.shader.port.pbr.specular.color";
    pub const PORT_PBR_ANISOTROPY_STRENGTH: &'static str = "acacia.shader.port.pbr.anisotropy.strength";
    pub const PORT_PBR_ANISOTROPY_ROTATION: &'static str = "acacia.shader.port.pbr.anisotropy.rotation";
    pub const PORT_PBR_ANISOTROPY_DIRECTION: &'static str = "acacia.shader.port.pbr.anisotropy.direction";
    pub const PORT_PBR_TRANSMISSION_FACTOR: &'static str = "acacia.shader.port.pbr.transmission.factor";
    pub const PORT_PBR_TRANSMISSION_THICKNESS: &'static str = "acacia.shader.port.pbr.transmission.thickness";
}

/// Return the canonical Shader Graph domain descriptor.
pub fn shader_graph_domain() -> DescriptorRef {
    descriptor(SHADER_GRAPH_DOMAIN_KEY).expect("static Shader Graph domain key is valid")
}

fn failure(message: impl Into<String>, diagnostics: impl IntoIterator<Item = GraphDiagnostic>) -> GraphCompileError {
    let mut collected = GraphDiagnostics::new();
    collected.extend(diagnostics);
    GraphCompileError {
        message: message.into(),
        diagnostics: collected,
    }
}

#[cfg(test)]
#[path = "tests/graph_authoring/mod.rs"]
mod tests;
