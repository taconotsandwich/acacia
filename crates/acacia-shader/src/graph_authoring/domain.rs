//! The Shader Graph nodes an author creates, as the domain's schema declares
//! them: each kind's ports in the order lowering reads them, and its default
//! property values. A parameter node reads a graph variable, so it is made
//! from the variable rather than listed here.

use acacia_core::{PortCapacity, PortDirection};
use acacia_graph::{
    DescriptorRef, DynamicPortPolicy, GraphValue, NodeCapabilities, NodeKindDescriptor, PortDescriptor, PortFlags,
    PortOrientation, PropertyDescriptor, descriptor,
};

use super::ShaderGraphDescriptorKeys as Keys;

mod custom_function;
mod inputs;
mod normals;

use inputs::Input;
mod uv_procedural;
mod vector_channel;

/// The value type of the color space conversion's mode, which lowering reads
/// as text.
const MODE_TYPE: &str = "acacia.shader.type.color_space_mode";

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
    )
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
            vec![output(Keys::PORT_CONSTANT_FLOAT_VALUE, "Value", Keys::TYPE_FLOAT)],
            value(Keys::TYPE_FLOAT, GraphValue::F64(0.0)),
        ),
        kind(
            Keys::NODE_CONSTANT_VEC2,
            "Vector 2",
            "Constants",
            vec![output(Keys::PORT_CONSTANT_VEC2_VALUE, "Value", Keys::TYPE_VEC2)],
            value(Keys::TYPE_VEC2, GraphValue::Vec2([0.0, 0.0])),
        ),
        kind(
            Keys::NODE_CONSTANT_VEC3,
            "Vector 3",
            "Constants",
            vec![output(Keys::PORT_CONSTANT_VEC3_VALUE, "Value", Keys::TYPE_VEC3)],
            value(Keys::TYPE_VEC3, GraphValue::Vec3([0.0, 0.0, 0.0])),
        ),
        kind(
            Keys::NODE_CONSTANT_VEC4,
            "Vector 4",
            "Constants",
            vec![output(Keys::PORT_CONSTANT_VEC4_VALUE, "Value", Keys::TYPE_VEC4)],
            value(Keys::TYPE_VEC4, GraphValue::Vec4([0.0, 0.0, 0.0, 0.0])),
        ),
        kind(
            Keys::NODE_CONSTANT_COLOR,
            "Color",
            "Constants",
            vec![output(Keys::PORT_CONSTANT_COLOR_VALUE, "Value", Keys::TYPE_COLOR)],
            value(Keys::TYPE_COLOR, GraphValue::Color([1.0, 1.0, 1.0, 1.0])),
        ),
        arithmetic(Keys::NODE_ADD, "Add"),
        arithmetic(Keys::NODE_SUBTRACT, "Subtract"),
        arithmetic(Keys::NODE_MULTIPLY, "Multiply"),
        arithmetic(Keys::NODE_DIVIDE, "Divide"),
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
        fixed(
            Keys::NODE_REFRACT,
            "Refract",
            "Math",
            &[
                Input::vec3("Incident", [0.0, 0.0, -1.0]),
                Input::vec3("Normal", [0.0, 0.0, 1.0]),
                Input::scalar("Eta", 1.0),
            ],
            "Direction",
            Keys::TYPE_VEC3,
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
        kind(
            Keys::NODE_VERTEX_UV,
            "Vertex UV",
            "Input",
            vec![output(Keys::PORT_VERTEX_UV_VALUE, "UV", Keys::TYPE_VEC2)],
            Vec::new(),
        ),
        geometry_input(Keys::NODE_VERTEX_COLOR, "Vertex Color", "Color", Keys::TYPE_COLOR),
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
            properties: vec![property(
                Keys::PROPERTY_MODE,
                "Mode",
                MODE_TYPE,
                GraphValue::String("srgb_to_linear".to_string()),
            )],
            ..fixed(
                Keys::NODE_COLOR_SPACE_CONVERSION,
                "Color Space Conversion",
                "Color",
                &[Input::vec3("Color", [0.0; 3])],
                "Color",
                Keys::TYPE_VEC3,
            )
        },
        kind(
            Keys::NODE_SAMPLE_TEXTURE_2D,
            "Sample Texture 2D",
            "Texture",
            vec![
                input(Keys::PORT_SAMPLE_TEXTURE, "Texture", Keys::TYPE_TEXTURE_2D),
                Input::uv().port(Keys::PORT_SAMPLE_UV),
                output(Keys::PORT_SAMPLE_COLOR, "Color", Keys::TYPE_COLOR),
            ],
            Vec::new(),
        ),
        fixed(
            Keys::NODE_GRADIENT,
            "Gradient",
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
            Keys::NODE_OUTPUT_UNLIT,
            "Unlit Output",
            "Output",
            vec![
                input(Keys::PORT_UNLIT_COLOR, "Color", Keys::TYPE_COLOR),
                input(Keys::PORT_UNLIT_ALPHA, "Alpha", Keys::TYPE_FLOAT),
            ],
            Vec::new(),
        ),
        kind(
            Keys::NODE_OUTPUT_PBR,
            "PBR Output",
            "Output",
            vec![
                input(Keys::PORT_PBR_ALBEDO, "Albedo", Keys::TYPE_COLOR),
                input(Keys::PORT_PBR_NORMAL, "Normal", Keys::TYPE_VEC3),
                input(Keys::PORT_PBR_METALLIC, "Metallic", Keys::TYPE_FLOAT),
                input(Keys::PORT_PBR_ROUGHNESS, "Roughness", Keys::TYPE_FLOAT),
                input(Keys::PORT_PBR_EMISSION, "Emission", Keys::TYPE_COLOR),
                input(Keys::PORT_PBR_AO, "AO", Keys::TYPE_FLOAT),
                input(Keys::PORT_PBR_ALPHA, "Alpha", Keys::TYPE_FLOAT),
            ],
            Vec::new(),
        ),
    ]
}

fn key_ref(key: &str) -> DescriptorRef {
    descriptor(key).expect("static Shader Graph descriptor is valid")
}

fn port(key: &str, name: &str, direction: PortDirection, data_type: &str) -> PortDescriptor {
    PortDescriptor {
        reference: key_ref(key),
        display_name: name.to_string(),
        direction,
        data_type: key_ref(data_type),
        capacity: match direction {
            PortDirection::Input => PortCapacity::Single,
            PortDirection::Output => PortCapacity::Multi,
        },
        order: 0,
        orientation: PortOrientation::Horizontal,
        default_value: None,
        flags: PortFlags::empty(),
    }
}

fn input(key: &str, name: &str, data_type: &str) -> PortDescriptor {
    port(key, name, PortDirection::Input, data_type)
}

fn output(key: &str, name: &str, data_type: &str) -> PortDescriptor {
    port(key, name, PortDirection::Output, data_type)
}

fn property(key: &str, name: &str, value_type: &str, default: GraphValue) -> PropertyDescriptor {
    PropertyDescriptor {
        reference: key_ref(key),
        display_name: name.to_string(),
        value_type: key_ref(value_type),
        default_value: Some(default),
        required: true,
        choices: Vec::new(),
        blank: None,
        element: None,
        choice_source: None,
    }
}

fn kind(
    key: &str,
    title: &str,
    category: &str,
    ports: Vec<PortDescriptor>,
    properties: Vec<PropertyDescriptor>,
) -> NodeKindDescriptor {
    NodeKindDescriptor {
        reference: key_ref(key),
        version: acacia_graph::BUILTIN_NODE_KIND_VERSION,
        title: title.to_string(),
        category: category.to_string(),
        icon: None,
        search_terms: Vec::new(),
        documentation: None,
        ports: ports
            .into_iter()
            .zip(0..)
            .map(|(port, order)| PortDescriptor { order, ..port })
            .collect(),
        properties,
        capabilities: NodeCapabilities::SELECTABLE
            | NodeCapabilities::MOVABLE
            | NodeCapabilities::DELETABLE
            | NodeCapabilities::COPYABLE
            | NodeCapabilities::DUPLICABLE,
        dynamic_ports: DynamicPortPolicy::None,
        semantic_parents: Vec::new(),
        view_key: None,
        instance_kind: None,
        ordered_children: false,
    }
}

fn geometry_input(key: &str, title: &str, name: &str, data_type: &str) -> NodeKindDescriptor {
    kind(
        key,
        title,
        "Input",
        vec![output(Keys::PORT_OUTPUT, name, data_type)],
        Vec::new(),
    )
}

fn arithmetic(key: &str, title: &str) -> NodeKindDescriptor {
    let identity = if matches!(key, Keys::NODE_MULTIPLY | Keys::NODE_DIVIDE) {
        1.0
    } else {
        0.0
    };
    kind(
        key,
        title,
        "Math",
        vec![
            input_default(
                Keys::PORT_ARITHMETIC_A,
                "A",
                Keys::TYPE_FLOAT,
                GraphValue::F64(identity),
            ),
            input_default(
                Keys::PORT_ARITHMETIC_B,
                "B",
                Keys::TYPE_FLOAT,
                GraphValue::F64(identity),
            ),
            output(Keys::PORT_ARITHMETIC_RESULT, "Result", Keys::TYPE_FLOAT),
        ],
        Vec::new(),
    )
}

fn math(key: &str, title: &str, inputs: &[(&str, f64)]) -> NodeKindDescriptor {
    let inputs: Vec<_> = inputs.iter().map(|(name, value)| Input::scalar(name, *value)).collect();
    fixed(key, title, "Math", &inputs, "Result", Keys::TYPE_FLOAT)
}

/// A node with named positional inputs and one output.
fn fixed(
    key: &str,
    title: &str,
    category: &str,
    inputs: &[Input<'_>],
    output_name: &str,
    output_type: &str,
) -> NodeKindDescriptor {
    const INPUT_KEYS: [&str; 5] = [
        Keys::PORT_INPUT_0,
        Keys::PORT_INPUT_1,
        Keys::PORT_INPUT_2,
        Keys::PORT_INPUT_3,
        Keys::PORT_INPUT_4,
    ];
    let mut ports: Vec<_> = inputs
        .iter()
        .enumerate()
        .map(|(index, input)| input.port(INPUT_KEYS[index]))
        .collect();
    ports.push(output(Keys::PORT_OUTPUT, output_name, output_type));
    kind(key, title, category, ports, Vec::new())
}

fn input_default(key: &str, name: &str, ty: &str, value: GraphValue) -> PortDescriptor {
    PortDescriptor {
        default_value: Some(value),
        ..input(key, name, ty)
    }
}
