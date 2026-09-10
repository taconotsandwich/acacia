use acacia_rhi::GraphicsFeatures;
use naga::valid::{Capabilities as N, ValidationFlags, Validator};

pub(super) fn baseline() -> N {
    N::EARLY_DEPTH_TEST
        | N::SHADER_FLOAT16_IN_FLOAT32
        | N::TEXTURE_ATOMIC
        | N::MEMORY_DECORATION_COHERENT
        | N::MEMORY_DECORATION_VOLATILE
}

pub(super) fn features() -> [(GraphicsFeatures, N); 11] {
    use GraphicsFeatures as G;
    [
        (G::IMMEDIATE_DATA, N::IMMEDIATES),
        (
            G::TEXTURE_BINDING_ARRAY,
            N::TEXTURE_AND_SAMPLER_BINDING_ARRAY,
        ),
        (G::BUFFER_BINDING_ARRAY, N::BUFFER_BINDING_ARRAY),
        (
            G::STORAGE_RESOURCE_BINDING_ARRAY,
            N::STORAGE_BUFFER_BINDING_ARRAY | N::STORAGE_TEXTURE_BINDING_ARRAY,
        ),
        (
            G::TEXTURE_FORMAT_16BIT_NORM,
            N::STORAGE_TEXTURE_16BIT_NORM_FORMATS,
        ),
        (G::CUBE_ARRAY_TEXTURES, N::CUBE_ARRAY_TEXTURES),
        (G::DUAL_SOURCE_BLENDING, N::DUAL_SOURCE_BLENDING),
        (G::MULTIVIEW, N::MULTIVIEW),
        (G::SHADER_F16, N::SHADER_FLOAT16),
        (
            G::SAMPLED_TEXTURE_STORAGE_BUFFER_NON_UNIFORM_INDEX,
            N::TEXTURE_AND_SAMPLER_BINDING_ARRAY_NON_UNIFORM_INDEXING
                | N::STORAGE_BUFFER_BINDING_ARRAY_NON_UNIFORM_INDEXING,
        ),
        (
            G::UNIFORM_BUFFER_STORAGE_TEXTURE_NON_UNIFORM_INDEX,
            N::BUFFER_BINDING_ARRAY_NON_UNIFORM_INDEXING
                | N::STORAGE_TEXTURE_BINDING_ARRAY_NON_UNIFORM_INDEXING,
        ),
    ]
}

pub(super) fn supported() -> N {
    features()
        .iter()
        .fold(baseline() | N::MULTISAMPLED_SHADING, |all, (_, caps)| {
            all | *caps
        })
}

pub(super) fn reflect(module: &naga::Module) -> (GraphicsFeatures, bool) {
    // Ask the same validator which optional capabilities this emitted module needs.
    // This runs only while baking; it avoids maintaining a second IR feature scanner.
    let mut needed = supported();
    let mut required = GraphicsFeatures::empty();
    for (feature, capabilities) in features() {
        if Validator::new(ValidationFlags::all(), needed - capabilities)
            .validate(module)
            .is_err()
        {
            required |= feature;
        } else {
            needed -= capabilities;
        }
    }
    let sample_rate_shading =
        Validator::new(ValidationFlags::all(), needed - N::MULTISAMPLED_SHADING)
            .validate(module)
            .is_err();
    (required, sample_rate_shading)
}
