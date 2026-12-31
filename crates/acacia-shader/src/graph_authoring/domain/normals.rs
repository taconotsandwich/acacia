use super::builders::{fixed, input_default, kind, output};
use super::{Input, Keys};
use acacia_graph::{GraphValue, NodeKindDescriptor};

pub(super) fn unpack() -> NodeKindDescriptor {
    kind(
        Keys::NODE_NORMAL_UNPACK,
        "Normal Unpack",
        "Normal",
        vec![
            input_default(
                Keys::PORT_INPUT_0,
                "Sample",
                Keys::TYPE_COLOR,
                GraphValue::Color([0.5, 0.5, 1.0, 1.0]),
            ),
            Input::scalar("Strength", 1.0).port(Keys::PORT_INPUT_1),
            output(Keys::PORT_OUTPUT, "Normal", Keys::TYPE_VEC3),
        ],
        Vec::new(),
    )
}

pub(super) fn strength() -> NodeKindDescriptor {
    fixed(
        Keys::NODE_NORMAL_STRENGTH,
        "Normal Strength",
        "Normal",
        &[Input::vec3("Normal", [0.0, 0.0, 1.0]), Input::scalar("Strength", 1.0)],
        "Normal",
        Keys::TYPE_VEC3,
    )
}

pub(super) fn blend() -> NodeKindDescriptor {
    fixed(
        Keys::NODE_NORMAL_BLEND,
        "Normal Blend",
        "Normal",
        &[
            Input::vec3("Base", [0.0, 0.0, 1.0]),
            Input::vec3("Detail", [0.0, 0.0, 1.0]),
        ],
        "Normal",
        Keys::TYPE_VEC3,
    )
}

pub(super) fn tangent_to_world() -> NodeKindDescriptor {
    fixed(
        Keys::NODE_TANGENT_TO_WORLD,
        "Tangent to World",
        "Normal",
        &[Input::vec3("Normal", [0.0, 0.0, 1.0])],
        "World Normal",
        Keys::TYPE_VEC3,
    )
}
