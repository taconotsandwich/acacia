// The shared G-buffer header: model2, extension2, profile4 bits.
const SHADING_MODEL_STANDARD: u32 = 0u;
const SHADING_MODEL_HAIR: u32 = 1u;
const SHADING_MODEL_EYE: u32 = 2u;
const GBUFFER_EXTENSION_NONE: u32 = 0u;
const GBUFFER_EXTENSION_COAT: u32 = 1u;
const GBUFFER_EXTENSION_SHEEN: u32 = 2u;
const GBUFFER_EXTENSION_ANISOTROPY: u32 = 3u;

fn gbuffer_header(model: u32, extension: u32, profile: u32) -> u32 {
    return model | (extension << 2u) | (profile << 4u);
}
fn gbuffer_header_model(header: u32) -> u32 { return header & 3u; }
fn gbuffer_header_extension(header: u32) -> u32 { return (header >> 2u) & 3u; }
fn gbuffer_header_profile(header: u32) -> u32 { return header >> 4u; }
fn gbuffer_has_subsurface_payload(header: u32) -> bool {
    let model = gbuffer_header_model(header);
    return gbuffer_header_profile(header) != 0u && gbuffer_header_extension(header) == GBUFFER_EXTENSION_NONE
        && (model == SHADING_MODEL_STANDARD || model == SHADING_MODEL_EYE);
}
