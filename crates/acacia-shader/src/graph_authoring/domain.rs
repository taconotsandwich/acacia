//! The Shader Graph nodes an author creates, as the domain's schema declares
//! them: each kind's ports in the order lowering reads them, and its default
//! property values.

use acacia_graph::{DynamicPortPolicy, GraphValue, NodeKindDescriptor, PropertyDescriptor};

use super::ShaderGraphDescriptorKeys as Keys;

mod builders;
mod custom_function;
mod inputs;
mod normals;
mod outputs;
mod textures;
mod uv_procedural;
mod vector_channel;

use builders::{
    asset_property, choice, fixed, geometry_input, key_ref, kind, math, output, property, variable_property,
};
use inputs::Input;

pub fn shader_graph_node_is_polymorphic(kind: &str) -> bool {
    matches!(
        kind,
        Keys::NODE_ADD
            | Keys::NODE_SUBTRACT
            | Keys::NODE_MULTIPLY
            | Keys::NODE_DIVIDE
            | Keys::NODE_POWER
            | Keys::NODE_MIN
            | Keys::NODE_MAX
            | Keys::NODE_STEP
            | Keys::NODE_ATAN2
            | Keys::NODE_SQRT
            | Keys::NODE_ABS
            | Keys::NODE_NEGATE
            | Keys::NODE_ONE_MINUS
            | Keys::NODE_SATURATE
            | Keys::NODE_SIN
            | Keys::NODE_COS
            | Keys::NODE_TAN
            | Keys::NODE_ASIN
            | Keys::NODE_ACOS
            | Keys::NODE_LERP
            | Keys::NODE_CLAMP
            | Keys::NODE_SMOOTH_STEP
            | Keys::NODE_REMAP
            | Keys::NODE_DOT
            | Keys::NODE_NORMALIZE
            | Keys::NODE_LENGTH
            | Keys::NODE_DISTANCE
            | Keys::NODE_REFLECT
            | Keys::NODE_SPLIT
            | Keys::NODE_SWIZZLE
            | Keys::NODE_BRANCH
    )
}

/// Whether the port `port` of a node of kind `kind` takes any numeric type.
/// A Branch selects on a Bool, so its predicate keeps its own type.
pub fn shader_graph_port_is_polymorphic(kind: &str, port: &str) -> bool {
    shader_graph_node_is_polymorphic(kind) && !(kind == Keys::NODE_BRANCH && port == Keys::PORT_INPUT_0)
}

/// Every node kind the palette offers, in palette order.
pub fn shader_graph_node_kinds() -> Vec<NodeKindDescriptor> {
    let value =
        |data_type: &str, default: GraphValue| vec![property(Keys::PROPERTY_VALUE, "Value", data_type, default)];
    vec![
        kind(
            Keys::NODE_CONSTANT_FLOAT,
            "Float",
            "Constants",
            vec![output(Keys::PORT_OUTPUT, "Value", Keys::TYPE_FLOAT)],
            value(Keys::TYPE_FLOAT, GraphValue::F64(0.0)),
        ),
        kind(
            Keys::NODE_CONSTANT_VEC2,
            "Vector 2",
            "Constants",
            vec![output(Keys::PORT_OUTPUT, "Value", Keys::TYPE_VEC2)],
            value(Keys::TYPE_VEC2, GraphValue::Vec2([0.0, 0.0])),
        ),
        kind(
            Keys::NODE_CONSTANT_VEC3,
            "Vector 3",
            "Constants",
            vec![output(Keys::PORT_OUTPUT, "Value", Keys::TYPE_VEC3)],
            value(Keys::TYPE_VEC3, GraphValue::Vec3([0.0, 0.0, 0.0])),
        ),
        kind(
            Keys::NODE_CONSTANT_VEC4,
            "Vector 4",
            "Constants",
            vec![output(Keys::PORT_OUTPUT, "Value", Keys::TYPE_VEC4)],
            value(Keys::TYPE_VEC4, GraphValue::Vec4([0.0, 0.0, 0.0, 0.0])),
        ),
        kind(
            Keys::NODE_CONSTANT_COLOR,
            "Color",
            "Constants",
            vec![output(Keys::PORT_OUTPUT, "Value", Keys::TYPE_COLOR)],
            value(Keys::TYPE_COLOR, GraphValue::Color([1.0, 1.0, 1.0, 1.0])),
        ),
        math(Keys::NODE_ADD, "Add", &[("A", 0.0), ("B", 0.0)]),
        math(Keys::NODE_SUBTRACT, "Subtract", &[("A", 0.0), ("B", 0.0)]),
        math(Keys::NODE_MULTIPLY, "Multiply", &[("A", 1.0), ("B", 1.0)]),
        math(Keys::NODE_DIVIDE, "Divide", &[("A", 1.0), ("B", 1.0)]),
        math(Keys::NODE_POWER, "Power", &[("Base", 0.0), ("Exponent", 1.0)]),
        math(Keys::NODE_MIN, "Min", &[("A", 0.0), ("B", 0.0)]),
        math(Keys::NODE_MAX, "Max", &[("A", 0.0), ("B", 0.0)]),
        math(Keys::NODE_STEP, "Step", &[("Edge", 0.0), ("In", 0.0)]),
        math(Keys::NODE_ATAN2, "ATan2", &[("Y", 0.0), ("X", 1.0)]),
        math(Keys::NODE_SQRT, "Sqrt", &[("In", 0.0)]),
        math(Keys::NODE_ABS, "Abs", &[("In", 0.0)]),
        math(Keys::NODE_NEGATE, "Negate", &[("In", 0.0)]),
        math(Keys::NODE_ONE_MINUS, "One Minus", &[("In", 0.0)]),
        math(Keys::NODE_SATURATE, "Saturate", &[("In", 0.0)]),
        math(Keys::NODE_SIN, "Sin", &[("In", 0.0)]),
        math(Keys::NODE_COS, "Cos", &[("In", 0.0)]),
        math(Keys::NODE_TAN, "Tan", &[("In", 0.0)]),
        math(Keys::NODE_ASIN, "ASin", &[("In", 0.0)]),
        math(Keys::NODE_ACOS, "ACos", &[("In", 0.0)]),
        math(Keys::NODE_LERP, "Lerp", &[("A", 0.0), ("B", 1.0), ("T", 0.0)]),
        math(Keys::NODE_CLAMP, "Clamp", &[("In", 0.0), ("Min", 0.0), ("Max", 1.0)]),
        math(
            Keys::NODE_SMOOTH_STEP,
            "Smooth Step",
            &[("Edge 1", 0.0), ("Edge 2", 1.0), ("In", 0.0)],
        ),
        fixed(
            Keys::NODE_BRANCH,
            "Branch",
            "Logic",
            &[
                Input::boolean("Predicate", false),
                Input::scalar("True", 1.0),
                Input::scalar("False", 0.0),
            ],
            "Result",
            Keys::TYPE_FLOAT,
        ),
        fixed(
            Keys::NODE_REMAP,
            "Remap",
            "Math",
            &[
                Input::scalar("In", 0.0),
                Input::scalar("In Min", 0.0),
                Input::scalar("In Max", 1.0),
                Input::scalar("Out Min", 0.0),
                Input::scalar("Out Max", 1.0),
            ],
            "Result",
            Keys::TYPE_FLOAT,
        ),
        vector_channel::vector(
            Keys::NODE_DOT,
            "Dot",
            &[("A", [0.0; 3]), ("B", [0.0; 3])],
            Keys::TYPE_FLOAT,
        ),
        vector_channel::vector(
            Keys::NODE_CROSS,
            "Cross",
            &[("A", [1.0, 0.0, 0.0]), ("B", [0.0, 1.0, 0.0])],
            Keys::TYPE_VEC3,
        ),
        vector_channel::vector(
            Keys::NODE_NORMALIZE,
            "Normalize",
            &[("In", [0.0, 0.0, 1.0])],
            Keys::TYPE_VEC3,
        ),
        vector_channel::vector(Keys::NODE_LENGTH, "Length", &[("In", [0.0; 3])], Keys::TYPE_FLOAT),
        vector_channel::vector(
            Keys::NODE_DISTANCE,
            "Distance",
            &[("A", [0.0; 3]), ("B", [0.0; 3])],
            Keys::TYPE_FLOAT,
        ),
        vector_channel::vector(
            Keys::NODE_REFLECT,
            "Reflect",
            &[("Incident", [0.0, 0.0, -1.0]), ("Normal", [0.0, 0.0, 1.0])],
            Keys::TYPE_VEC3,
        ),
        fixed(
            Keys::NODE_REFRACT,
            "Refract",
            "Vector",
            &[
                Input::vec3("Incident", [0.0, 0.0, -1.0]),
                Input::vec3("Normal", [0.0, 0.0, 1.0]),
                Input::scalar("Eta", 1.0),
            ],
            "Direction",
            Keys::TYPE_VEC3,
        ),
        vector_channel::split(),
        vector_channel::combine(),
        vector_channel::swizzle(),
        geometry_input(Keys::NODE_SCREEN_POSITION, "Screen Position", "UV", Keys::TYPE_VEC2),
        geometry_input(
            Keys::NODE_CAMERA_POSITION,
            "Camera Position",
            "Position",
            Keys::TYPE_VEC3,
        ),
        geometry_input(Keys::NODE_WORLD_POSITION, "World Position", "Position", Keys::TYPE_VEC3),
        geometry_input(
            Keys::NODE_VIEW_DIRECTION,
            "View Direction",
            "Direction",
            Keys::TYPE_VEC3,
        ),
        geometry_input(
            Keys::NODE_NORMAL_DIRECTION,
            "Normal Direction",
            "Normal",
            Keys::TYPE_VEC3,
        ),
        geometry_input(Keys::NODE_VERTEX_UV, "Vertex UV", "UV", Keys::TYPE_VEC2),
        geometry_input(Keys::NODE_VERTEX_COLOR, "Vertex Color", "Color", Keys::TYPE_COLOR),
        kind(
            Keys::NODE_PARAMETER,
            "Parameter",
            "Input",
            vec![output(Keys::PORT_OUTPUT, "Value", Keys::TYPE_FLOAT)],
            vec![variable_property(Keys::PROPERTY_VARIABLE, "Variable")],
        ),
        uv_procedural::tiling_offset(),
        uv_procedural::rotate(),
        fixed(
            Keys::NODE_POLAR,
            "Polar Coordinates",
            "UV",
            &[Input::uv()],
            "UV",
            Keys::TYPE_VEC2,
        ),
        fixed(
            Keys::NODE_SPHERIZE,
            "Spherize",
            "UV",
            &[Input::uv(), Input::scalar("Strength", 0.0)],
            "UV",
            Keys::TYPE_VEC2,
        ),
        fixed(
            Keys::NODE_FLIPBOOK,
            "Flipbook",
            "UV",
            &[
                Input::uv(),
                Input::scalar("Frame", 0.0),
                Input::scalar("Columns", 1.0),
                Input::scalar("Rows", 1.0),
            ],
            "UV",
            Keys::TYPE_VEC2,
        ),
        uv_procedural::procedural(Keys::NODE_NOISE_PERLIN, "Perlin Noise"),
        uv_procedural::procedural(Keys::NODE_CHECKERBOARD, "Checkerboard"),
        fixed(
            Keys::NODE_NOISE_SIMPLEX,
            "Simplex Noise",
            "Noise",
            &[Input::uv(), Input::scalar("Scale", 1.0)],
            "Value",
            Keys::TYPE_FLOAT,
        ),
        fixed(
            Keys::NODE_NOISE_VALUE,
            "Value Noise",
            "Noise",
            &[Input::uv(), Input::scalar("Scale", 1.0)],
            "Value",
            Keys::TYPE_FLOAT,
        ),
        fixed(
            Keys::NODE_NOISE_VORONOI,
            "Voronoi Noise",
            "Noise",
            &[Input::uv(), Input::scalar("Scale", 1.0)],
            "Value",
            Keys::TYPE_FLOAT,
        ),
        fixed(
            Keys::NODE_SHAPE_CIRCLE,
            "Circle",
            "Shape",
            &[
                Input::uv(),
                Input::vec2("Center", [0.5, 0.5]),
                Input::scalar("Radius", 0.5),
            ],
            "Distance",
            Keys::TYPE_FLOAT,
        ),
        fixed(
            Keys::NODE_SHAPE_RECT,
            "Rectangle",
            "Shape",
            &[
                Input::uv(),
                Input::vec2("Center", [0.5, 0.5]),
                Input::vec2("Half Size", [0.5, 0.5]),
            ],
            "Distance",
            Keys::TYPE_FLOAT,
        ),
        fixed(
            Keys::NODE_SHAPE_ROUNDED_RECT,
            "Rounded Rectangle",
            "Shape",
            &[
                Input::uv(),
                Input::vec2("Center", [0.5, 0.5]),
                Input::vec2("Half Size", [0.5, 0.5]),
                Input::scalar("Corner Radius", 0.0),
            ],
            "Distance",
            Keys::TYPE_FLOAT,
        ),
        fixed(
            Keys::NODE_SHAPE_POLYGON,
            "Polygon",
            "Shape",
            &[
                Input::uv(),
                Input::vec2("Center", [0.5, 0.5]),
                Input::scalar("Radius", 0.5),
                Input::scalar("Sides", 3.0),
            ],
            "Distance",
            Keys::TYPE_FLOAT,
        ),
        NodeKindDescriptor {
            properties: vec![PropertyDescriptor {
                choices: vec![
                    choice(Keys::COLOR_SPACE_SRGB_TO_LINEAR, "sRGB to Linear"),
                    choice(Keys::COLOR_SPACE_LINEAR_TO_SRGB, "Linear to sRGB"),
                    choice(Keys::COLOR_SPACE_RGB_TO_HSV, "RGB to HSV"),
                    choice(Keys::COLOR_SPACE_HSV_TO_RGB, "HSV to RGB"),
                ],
                ..property(
                    Keys::PROPERTY_MODE,
                    "Mode",
                    Keys::TYPE_COLOR_SPACE_MODE,
                    GraphValue::Enum(key_ref(Keys::COLOR_SPACE_SRGB_TO_LINEAR).key),
                )
            }],
            ..fixed(
                Keys::NODE_COLOR_SPACE_CONVERSION,
                "Color Space Conversion",
                "Color",
                &[Input::vec3("Color", [0.0; 3])],
                "Color",
                Keys::TYPE_VEC3,
            )
        },
        textures::sample_2d(),
        textures::lod(),
        textures::gradient(),
        textures::bias(),
        fixed(
            Keys::NODE_SAMPLE_RAMP,
            "Sample Ramp",
            "Texture",
            &[
                Input::required("Texture", Keys::TYPE_TEXTURE_2D),
                Input::scalar("T", 0.0),
            ],
            "Color",
            Keys::TYPE_COLOR,
        ),
        fixed(
            Keys::NODE_TEXTURE_SIZE,
            "Texture Size",
            "Texture",
            &[Input::required("Texture", Keys::TYPE_TEXTURE_2D)],
            "Size",
            Keys::TYPE_VEC2,
        ),
        normals::unpack(),
        normals::strength(),
        normals::blend(),
        normals::tangent_to_world(),
        custom_function::node_kind(),
        kind(
            Keys::NODE_SUBGRAPH_INPUT,
            "Subgraph Input",
            "Subgraph",
            vec![output(Keys::PORT_OUTPUT, "Value", Keys::TYPE_FLOAT)],
            vec![variable_property(Keys::PROPERTY_VARIABLE, "Variable")],
        ),
        NodeKindDescriptor {
            dynamic_ports: DynamicPortPolicy::InputsAndOutputs,
            ..kind(
                Keys::NODE_SUBGRAPH,
                "Subgraph",
                "Subgraph",
                Vec::new(),
                vec![asset_property(
                    Keys::PROPERTY_SUBGRAPH,
                    "Subgraph",
                    Keys::TYPE_SHADER_SUBGRAPH,
                )],
            )
        },
        outputs::unlit(),
        outputs::pbr(),
        outputs::subgraph(),
    ]
}
