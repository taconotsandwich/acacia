//! Intermediate representation for shader graphs.
//!
//! A `GraphIR` is a DAG of typed nodes (`NodeIR`) connected by edges (`EdgeIR`)
//! that terminates in a single `Master` node. The compiler lowers it to WGSL.
//! This module is pure data — no GPU, no `acacia-material` dependency.

use acacia_core::AssetId;

/// Node identifier.
pub type NodeId = u32;

/// Which lighting / master model a graph targets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MasterType {
    Pbr,
    Unlit,
}

impl MasterType {
    /// The surface function the engine's passes call for this master.
    pub fn surface_function(self) -> &'static str {
        match self {
            Self::Pbr => "sample_pbr_surface",
            Self::Unlit => "sample_unlit_surface",
        }
    }
}

/// Port/value types that can flow through the graph.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PortType {
    Float,
    Vec2,
    Vec3,
    Vec4,
    Color,
    Int,
    UInt,
    Bool,
    Mat3,
    Mat4,
    Texture2D,
    TextureCube,
    Texture2DArray,
    Sampler,
    SamplerComparison,
}

/// A single computation node in the graph.
#[derive(Clone, Debug, PartialEq)]
pub struct NodeIR {
    pub id: NodeId,
    pub kind: NodeKind,
}

/// An inline-WGSL custom function node. The `wgsl` text must define
/// a function named `fn_name` whose signature matches `inputs -> output`; it is
/// injected once into the module and called at the node's site.
#[derive(Clone, Debug, PartialEq)]
pub struct CustomFn {
    pub fn_name: String,
    pub wgsl: String,
    pub inputs: Vec<PortType>,
    pub output: PortType,
}

/// Node operations. This enum grows per implementation milestone; A1 added
/// constants + the master, A3 the math/trig/channel/input/vertex library.
#[derive(Clone, Debug, PartialEq)]
pub enum NodeKind {
    // -- Constants --
    ConstFloat(f32),
    ConstVec2([f32; 2]),
    ConstVec3([f32; 3]),
    ConstVec4([f32; 4]),
    ConstColor([f32; 4]),
    ConstInt(i32),
    ConstUInt(u32),
    /// A Bool, held as a `u32` that is 0 or 1 like a Bool property.
    ConstBool(bool),

    // -- Math: binary (polymorphic T) --
    Add,
    Subtract,
    Multiply,
    Divide,
    Power,
    Min,
    Max,
    Step,
    ATan2,

    // -- Math: unary (polymorphic T) --
    Sqrt,
    Abs,
    Negate,
    OneMinus,
    Saturate,
    Sin,
    Cos,
    Tan,
    ASin,
    ACos,

    // -- Math: ternary (polymorphic T) --
    Lerp,
    Clamp,
    SmoothStep,

    // -- Logic --
    /// `cond: Bool, true: T, false: T -> T`; both branches are evaluated.
    Branch,
    /// Its one input converted to the given type, as an edge into a port of
    /// that type converts it. Stands where an inlined subgraph's interface
    /// was, so its ports keep their declared types.
    Convert(PortType),

    // -- Vector ops --
    Dot,
    Cross,
    Normalize,
    Length,
    Distance,
    Reflect,

    // -- Tangent-space normals --
    /// Decode RGB in [0, 1], scaling tangent-space XY by strength.
    NormalUnpack,
    /// Scale tangent-space XY, preserving Z.
    NormalStrength,
    /// Reoriented normal mapping: rotate Detail onto Base.
    NormalBlend,
    /// Transform a tangent-space normal through the mesh tangent frame.
    TangentToWorld,

    // -- Channel --
    Split,
    Combine,
    Swizzle(String),

    // -- Properties / textures --
    /// References an exposed property by name. Scalar/vector properties resolve
    /// to a uniform field; texture properties resolve to a binding.
    Property(String),
    /// `textureSample(tex, sampler, uv)`. Inputs: 0 = texture, 1 = uv.
    Sample2D,
    /// Explicit mip level. Inputs: 0 = texture, 1 = uv, 2 = LOD (Float).
    Sample2DLod,
    /// Explicit UV gradients. Inputs: 0 = texture, 1 = uv, 2 = ddx, 3 = ddy (Vec2).
    Sample2DGradient,
    /// Implicit mip selection plus bias. Inputs: 0 = texture, 1 = uv, 2 = bias (Float).
    Sample2DBias,
    /// `textureSample(cube, sampler, dir)`. Inputs: 0 = TextureCube, 1 = direction (Vec3).
    SampleCube,
    /// `textureSample(arr, sampler, uv, layer)`. Inputs: 0 = Texture2DArray, 1 = uv (Vec2), 2 = layer (Float).
    SampleArray,

    // -- UV --
    /// `uv * tiling + offset`. Inputs: 0 = uv, 1 = tiling, 2 = offset (Vec2).
    TilingOffset,
    /// 2D rotation around a center. Inputs: 0 = uv, 1 = center, 2 = angle.
    Rotate,

    // -- Procedural --
    /// Gradient/value noise in [-1, 1]. Inputs: 0 = uv (Vec2), 1 = scale (Float).
    NoisePerlin,
    /// Checkerboard pattern (0/1). Inputs: 0 = uv (Vec2), 1 = scale (Float).
    Checkerboard,
    /// 2D simplex noise in ~[-1, 1]. Inputs: 0 = uv (Vec2), 1 = scale (Float).
    NoiseSimplex,
    /// 2D value noise in ~[-1, 1]. Inputs: 0 = uv (Vec2), 1 = scale (Float).
    NoiseValue,
    /// Voronoi/cellular noise (distance to nearest cell point, ~[0, 1.4]).
    /// Inputs: 0 = uv (Vec2), 1 = scale (Float).
    NoiseVoronoi,

    // -- Procedural: signed-distance shapes (negative inside) --
    /// SDF circle. Inputs: 0 = uv (Vec2), 1 = center (Vec2), 2 = radius (Float).
    ShapeCircle,
    /// SDF box. Inputs: 0 = uv (Vec2), 1 = center (Vec2), 2 = half-size (Vec2).
    ShapeRect,
    /// SDF rounded box. Inputs: 0 = uv, 1 = center, 2 = half-size (Vec2), 3 = corner radius (Float).
    ShapeRoundedRect,
    /// SDF regular polygon. Inputs: 0 = uv, 1 = center, 2 = radius (Float), 3 = sides (Float, clamped ≥3).
    ShapePolygon,

    // -- Transform / UV --
    /// Cartesian UV (around 0.5) to polar `(radius, angle)`. Inputs: 0 = uv (Vec2).
    Polar,
    /// Spherical/fish-eye UV distortion. Inputs: 0 = uv (Vec2), 1 = strength (Float).
    Spherize,
    /// Atlas flipbook UV. Inputs: 0 = uv (Vec2), 1 = frame (Float), 2 = cols (Float), 3 = rows (Float).
    Flipbook,

    // -- Math / range --
    /// Remap a value from `[in_min, in_max]` to `[out_min, out_max]` (no clamp).
    /// Inputs: 0 = value (T), 1 = in_min, 2 = in_max, 3 = out_min, 4 = out_max.
    Remap,
    /// `refract(i, n, eta)`. Inputs: 0 = incident (Vec3), 1 = normal (Vec3), 2 = eta/IOR (Float).
    Refract,

    // -- Color --
    /// Convert a color between spaces. The string is the mode: `hsv_to_rgb`,
    /// `rgb_to_hsv`, `linear_to_srgb`, or `srgb_to_linear`. Input: 0 = color (Vec3).
    ColorSpaceConversion(String),

    // -- Texture info --
    /// Sample a 1D ramp texture at `t`. Inputs: 0 = ramp (Texture2D), 1 = t (Float).
    SampleRamp,
    /// Texture resolution in texels (Vec2). Inputs: 0 = texture (Texture2D).
    TextureSize,

    // -- Custom --
    /// Inline WGSL function. Inputs map positionally to the function arguments.
    CustomFunction(CustomFn),

    // -- Input (world/camera) --
    /// Normalized viewport UV from homogeneous clip position, with y down.
    ScreenPosition,
    CameraPosition,
    WorldPosition,
    ViewDirection,
    NormalDirection,

    // -- Vertex interpolators --
    VertexPosition,
    VertexNormal,
    VertexUV,
    VertexColor,

    /// Terminal node. Its concrete inputs are governed by `GraphIR::master_type`.
    Master,
}

impl NodeKind {
    /// Human-readable label for diagnostics.
    pub fn label(&self) -> &'static str {
        use NodeKind::*;
        match self {
            ConstFloat(_) => "ConstFloat",
            ConstVec2(_) => "ConstVec2",
            ConstVec3(_) => "ConstVec3",
            ConstVec4(_) => "ConstVec4",
            ConstColor(_) => "ConstColor",
            ConstInt(_) => "ConstInt",
            ConstUInt(_) => "ConstUInt",
            ConstBool(_) => "ConstBool",
            Add => "Add",
            Subtract => "Subtract",
            Multiply => "Multiply",
            Divide => "Divide",
            Power => "Power",
            Min => "Min",
            Max => "Max",
            Step => "Step",
            ATan2 => "ATan2",
            Sqrt => "Sqrt",
            Abs => "Abs",
            Negate => "Negate",
            OneMinus => "OneMinus",
            Saturate => "Saturate",
            Sin => "Sin",
            Cos => "Cos",
            Tan => "Tan",
            ASin => "ASin",
            ACos => "ACos",
            Lerp => "Lerp",
            Clamp => "Clamp",
            SmoothStep => "SmoothStep",
            Branch => "Branch",
            Convert(_) => "Convert",
            Dot => "Dot",
            Cross => "Cross",
            Normalize => "Normalize",
            Length => "Length",
            Distance => "Distance",
            Reflect => "Reflect",
            NormalUnpack => "NormalUnpack",
            NormalStrength => "NormalStrength",
            NormalBlend => "NormalBlend",
            TangentToWorld => "TangentToWorld",
            Split => "Split",
            Combine => "Combine",
            Swizzle(_) => "Swizzle",
            Property(_) => "Property",
            Sample2D => "Sample2D",
            Sample2DLod => "Sample2DLod",
            Sample2DGradient => "Sample2DGradient",
            Sample2DBias => "Sample2DBias",
            SampleCube => "SampleCube",
            SampleArray => "SampleArray",
            TilingOffset => "TilingOffset",
            Rotate => "Rotate",
            NoisePerlin => "NoisePerlin",
            Checkerboard => "Checkerboard",
            NoiseSimplex => "NoiseSimplex",
            NoiseValue => "NoiseValue",
            NoiseVoronoi => "NoiseVoronoi",
            ShapeCircle => "ShapeCircle",
            ShapeRect => "ShapeRect",
            ShapeRoundedRect => "ShapeRoundedRect",
            ShapePolygon => "ShapePolygon",
            Polar => "Polar",
            Spherize => "Spherize",
            Flipbook => "Flipbook",
            Remap => "Remap",
            Refract => "Refract",
            ColorSpaceConversion(_) => "ColorSpaceConversion",
            SampleRamp => "SampleRamp",
            TextureSize => "TextureSize",
            CustomFunction(_) => "CustomFunction",
            ScreenPosition => "ScreenPosition",
            CameraPosition => "CameraPosition",
            WorldPosition => "WorldPosition",
            ViewDirection => "ViewDirection",
            NormalDirection => "NormalDirection",
            VertexPosition => "VertexPosition",
            VertexNormal => "VertexNormal",
            VertexUV => "VertexUV",
            VertexColor => "VertexColor",
            Master => "Master",
        }
    }
}

/// A directed edge: `source_node.source_port -> target_node.target_port`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EdgeIR {
    pub source_node: NodeId,
    pub source_port: u32,
    pub target_node: NodeId,
    pub target_port: u32,
}

/// A validated authored default for an exposed material property.
#[derive(Clone, Debug, PartialEq)]
pub enum PropertyDefault {
    Float(f32),
    Vec2([f32; 2]),
    Vec3([f32; 3]),
    Vec4([f32; 4]),
    Color([f32; 4]),
    Int(i32),
    UInt(u32),
    Bool(bool),
    Texture2D(AssetId),
}

impl PropertyDefault {
    pub fn port_type(&self) -> PortType {
        match self {
            Self::Float(_) => PortType::Float,
            Self::Vec2(_) => PortType::Vec2,
            Self::Vec3(_) => PortType::Vec3,
            Self::Vec4(_) => PortType::Vec4,
            Self::Color(_) => PortType::Color,
            Self::Int(_) => PortType::Int,
            Self::UInt(_) => PortType::UInt,
            Self::Bool(_) => PortType::Bool,
            Self::Texture2D(_) => PortType::Texture2D,
        }
    }
}

/// An exposed material property (becomes a uniform field or texture binding).
/// Layout computation consumes it to produce uniform-field or texture-binding
/// metadata.
#[derive(Clone, Debug, PartialEq)]
pub struct PropertyIR {
    pub name: String,
    pub port_type: PortType,
    pub default_value: Option<PropertyDefault>,
    pub texture_color_space: acacia_core::TextureColorSpace,
    pub texture_wrap_mode: acacia_core::TextureWrapMode,
}

/// The complete shader graph.
#[derive(Clone, Debug, PartialEq)]
pub struct GraphIR {
    pub name: String,
    pub master_type: MasterType,
    pub nodes: Vec<NodeIR>,
    pub edges: Vec<EdgeIR>,
    pub properties: Vec<PropertyIR>,
}
