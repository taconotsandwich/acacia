use acacia_graph::NodeKindDescriptor;

use super::builders::fixed;
use super::{Input, Keys};

pub(super) fn sample_2d() -> NodeKindDescriptor {
    fixed(
        Keys::NODE_SAMPLE_TEXTURE_2D,
        "Sample Texture 2D",
        "Texture",
        &[Input::required("Texture", Keys::TYPE_TEXTURE_2D), Input::uv()],
        "Color",
        Keys::TYPE_COLOR,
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
