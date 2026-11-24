use acacia_graph::{GraphValue, NodeKindDescriptor};

use super::builders::{fixed, input_default, kind, output, property};
use super::{Input, Keys};

pub(super) fn vector(key: &str, title: &str, inputs: &[(&str, [f64; 3])], output_type: &str) -> NodeKindDescriptor {
    let inputs: Vec<_> = inputs.iter().map(|(name, value)| Input::vec3(name, *value)).collect();
    fixed(key, title, "Vector", &inputs, "Result", output_type)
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
