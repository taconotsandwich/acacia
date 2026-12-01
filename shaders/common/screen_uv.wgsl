// common/screen_uv.wgsl - Screen UV to and from normalized device coordinates
//
// Screen UV starts at the top-left corner of the target and runs down, the
// way texels are addressed; NDC y runs up. Every pass that rebuilds a position
// from a screen UV and a depth, or projects a position back to a screen UV,
// maps through these two so the flip between them lives in one place.

/// The NDC xy at screen UV `uv`.
fn uv_to_ndc(uv: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
}

/// The screen UV at NDC xy `ndc`.
fn ndc_to_uv(ndc: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
}

/// Unproject a screen UV and NDC depth using `inv_matrix` (view or world space).
fn unproject_pos(inv_matrix: mat4x4<f32>, uv: vec2<f32>, depth: f32) -> vec3<f32> {
    let ndc = vec4<f32>(uv_to_ndc(uv), depth, 1.0);
    let pos = inv_matrix * ndc;
    return pos.xyz / pos.w;
}
