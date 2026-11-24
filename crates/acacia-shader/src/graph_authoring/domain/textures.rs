use acacia_graph::NodeKindDescriptor;

use super::builders::{fixed, input, kind, output};
use super::{Input, Keys};

pub(super) fn sample_2d() -> NodeKindDescriptor {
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
    )
}

pub(super) fn lod() -> NodeKindDescriptor {
    fixed(
        Keys::NODE_SAMPLE_TEXTURE_2D_LOD,
        "Sample Texture 2D LOD",
        "Texture",
        &[
            Input::required("Texture", Keys::TYPE_TEXTURE_2D),
            Input::uv(),
            Input::scalar("LOD", 0.0),
        ],
        "Color",
        Keys::TYPE_COLOR,
    )
}

pub(super) fn gradient() -> NodeKindDescriptor {
    fixed(
        Keys::NODE_SAMPLE_TEXTURE_2D_GRADIENT,
        "Sample Texture 2D Gradient",
        "Texture",
        &[
            Input::required("Texture", Keys::TYPE_TEXTURE_2D),
            Input::uv(),
            Input::vec2("DDX", [0.0; 2]),
            Input::vec2("DDY", [0.0; 2]),
        ],
        "Color",
        Keys::TYPE_COLOR,
    )
}

pub(super) fn bias() -> NodeKindDescriptor {
    fixed(
        Keys::NODE_SAMPLE_TEXTURE_2D_BIAS,
        "Sample Texture 2D Bias",
        "Texture",
        &[
            Input::required("Texture", Keys::TYPE_TEXTURE_2D),
            Input::uv(),
            Input::scalar("Bias", 0.0),
        ],
        "Color",
        Keys::TYPE_COLOR,
    )
}
