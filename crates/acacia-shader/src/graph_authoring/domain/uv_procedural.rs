use acacia_graph::{GraphValue, NodeKindDescriptor};

use super::{Keys, input_default, kind, output};

pub(super) fn tiling_offset() -> NodeKindDescriptor {
    kind(
        Keys::NODE_TILING_OFFSET,
        "Tiling and Offset",
        "UV",
        vec![
            input_default(Keys::PORT_INPUT_0, "UV", Keys::TYPE_VEC2, GraphValue::Vec2([0.0, 0.0])),
            input_default(
                Keys::PORT_INPUT_1,
                "Tiling",
                Keys::TYPE_VEC2,
                GraphValue::Vec2([1.0, 1.0]),
            ),
            input_default(
                Keys::PORT_INPUT_2,
                "Offset",
                Keys::TYPE_VEC2,
                GraphValue::Vec2([0.0, 0.0]),
            ),
            output(Keys::PORT_OUTPUT, "UV", Keys::TYPE_VEC2),
        ],
        Vec::new(),
    )
}

pub(super) fn rotate() -> NodeKindDescriptor {
    kind(
        Keys::NODE_ROTATE,
        "Rotate",
        "UV",
        vec![
            input_default(Keys::PORT_INPUT_0, "UV", Keys::TYPE_VEC2, GraphValue::Vec2([0.0, 0.0])),
            input_default(
                Keys::PORT_INPUT_1,
                "Center",
                Keys::TYPE_VEC2,
                GraphValue::Vec2([0.5, 0.5]),
            ),
            input_default(Keys::PORT_INPUT_2, "Angle", Keys::TYPE_FLOAT, GraphValue::F64(0.0)),
            output(Keys::PORT_OUTPUT, "UV", Keys::TYPE_VEC2),
        ],
        Vec::new(),
    )
}

pub(super) fn procedural(key: &str, title: &str) -> NodeKindDescriptor {
    kind(
        key,
        title,
        "Noise",
        vec![
            input_default(Keys::PORT_INPUT_0, "UV", Keys::TYPE_VEC2, GraphValue::Vec2([0.0, 0.0])),
            input_default(Keys::PORT_INPUT_1, "Scale", Keys::TYPE_FLOAT, GraphValue::F64(1.0)),
            output(Keys::PORT_OUTPUT, "Value", Keys::TYPE_FLOAT),
        ],
        Vec::new(),
    )
}
