use acacia_graph::{GraphValue, NodeKindDescriptor, PortDescriptor};

use super::{Keys, fixed, input, kind, output, property};

pub(super) fn vector(key: &str, title: &str, inputs: &[(&str, [f64; 3])], output_type: &str) -> NodeKindDescriptor {
    let input_types = vec![Keys::TYPE_VEC3; inputs.len()];
    let mut definition = fixed(key, title, "Vector", &input_types, output_type);
    for (port, (name, default)) in definition.ports.iter_mut().zip(inputs) {
        port.display_name = (*name).to_string();
        port.default_value = Some(GraphValue::Vec3(*default));
    }
    definition.ports.last_mut().expect("vector output").display_name = "Result".to_string();
    definition
}

pub(super) fn split() -> NodeKindDescriptor {
    kind(
        Keys::NODE_SPLIT,
        "Split",
        "Channel",
        vec![
            input_default(
                Keys::PORT_INPUT_0,
                "In",
                Keys::TYPE_VEC4,
                GraphValue::Vec4([0.0, 0.0, 0.0, 1.0]),
            ),
            output(Keys::PORT_SPLIT_R, "R", Keys::TYPE_FLOAT),
            output(Keys::PORT_SPLIT_G, "G", Keys::TYPE_FLOAT),
            output(Keys::PORT_SPLIT_B, "B", Keys::TYPE_FLOAT),
            output(Keys::PORT_SPLIT_A, "A", Keys::TYPE_FLOAT),
        ],
        Vec::new(),
    )
}

pub(super) fn combine() -> NodeKindDescriptor {
    kind(
        Keys::NODE_COMBINE,
        "Combine",
        "Channel",
        vec![
            input_default(Keys::PORT_INPUT_0, "R", Keys::TYPE_FLOAT, GraphValue::F64(0.0)),
            input_default(Keys::PORT_INPUT_1, "G", Keys::TYPE_FLOAT, GraphValue::F64(0.0)),
            input_default(Keys::PORT_INPUT_2, "B", Keys::TYPE_FLOAT, GraphValue::F64(0.0)),
            input_default(Keys::PORT_INPUT_3, "A", Keys::TYPE_FLOAT, GraphValue::F64(1.0)),
            output(Keys::PORT_OUTPUT, "RGBA", Keys::TYPE_VEC4),
        ],
        Vec::new(),
    )
}

pub(super) fn swizzle() -> NodeKindDescriptor {
    kind(
        Keys::NODE_SWIZZLE,
        "Swizzle",
        "Channel",
        vec![
            input_default(
                Keys::PORT_INPUT_0,
                "In",
                Keys::TYPE_VEC4,
                GraphValue::Vec4([0.0, 0.0, 0.0, 1.0]),
            ),
            output(Keys::PORT_OUTPUT, "Result", Keys::TYPE_VEC4),
        ],
        vec![property(
            Keys::PROPERTY_MASK,
            "Mask",
            "acacia.shader.type.swizzle_mask",
            GraphValue::String("xyzw".to_string()),
        )],
    )
}

fn input_default(key: &str, name: &str, ty: &str, value: GraphValue) -> PortDescriptor {
    PortDescriptor {
        default_value: Some(value),
        ..input(key, name, ty)
    }
}
