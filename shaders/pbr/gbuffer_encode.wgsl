// pbr/gbuffer_encode.wgsl - The G-buffer encoding every geometry pass writes
// and the deferred lighting pass reads: albedo alpha holds the dielectric F0,
// the model target the shading model header and its extension slab, and the
// emissive alpha the slab's T.
//
// The model target (Rgba8Uint) holds the header in r (the model in bits 0-1,
// the extension in bits 2-3, the profile in bits 4-7) and the extension's
// E0-E2 in g, b and a. Terrain writes the same values from literals in its
// own fragment shader.

// The Standard model with no extension: the header and slab are all zero.
const GBUFFER_MODEL_STANDARD: vec4<u32> = vec4<u32>(0u);

// The dielectric F0 is stored as its square root, so that the default 0.04
// is exactly 51/255 and the brighter dielectrics keep a step of their own.
fn encode_dielectric_f0(f0: f32) -> f32 {
    return sqrt(clamp(f0, 0.0, 1.0));
}

fn decode_dielectric_f0(encoded: f32) -> f32 {
    return encoded * encoded;
}
