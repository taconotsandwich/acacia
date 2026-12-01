// common/material.wgsl - Shared bindless material records, UV transform, and tangent-space normal helpers

struct MaterialParams {
    base_color:   vec4<f32>,
    tiling:       vec2<f32>,
    offset:       vec2<f32>,
    alpha_cutoff: f32,
    has_texture:  u32,
    shininess:    f32,
    _pad:         f32,
};

// glTF KHR_texture_transform composition: scale by tiling, rotate about (0, 0), translate by offset.
fn transform_uv(uv: vec2<f32>, tiling: vec2<f32>, offset: vec2<f32>, rotation: f32) -> vec2<f32> {
    let scaled = uv * tiling;
    let c = cos(rotation);
    let s = sin(rotation);
    let rotated = vec2<f32>(c * scaled.x - s * scaled.y, s * scaled.x + c * scaled.y);
    return rotated + offset;
}

fn has_texture_flag(flags: u32, flag: u32) -> bool {
    return (flags & flag) != 0u;
}

struct UvTangentBasis {
    t:     vec3<f32>,
    b:     vec3<f32>,
    valid: bool,
};

fn uv_tangent_basis_for(
    world_normal: vec3<f32>,
    world_tangent: vec4<f32>,
    tiling: vec2<f32>,
    uv_rotation: f32,
) -> UvTangentBasis {
    let n = normalize(world_normal);
    let source_t = normalize(world_tangent.xyz - n * dot(n, world_tangent.xyz));
    let source_b = normalize(cross(n, source_t)) * world_tangent.w;
    let sx = tiling.x;
    let sy = tiling.y;
    let safe_sx = select(1.0, sx, abs(sx) > 1e-6);
    let safe_sy = select(1.0, sy, abs(sy) > 1e-6);
    let c = cos(uv_rotation);
    let s = sin(uv_rotation);
    let t_raw = source_t * (c / safe_sx) - source_b * (s / safe_sy);
    let b_raw = source_t * (s / safe_sx) + source_b * (c / safe_sy);
    let t_len = length(t_raw);
    let b_len = length(b_raw);
    let valid = abs(sx) > 1e-6 && abs(sy) > 1e-6 && t_len > 1e-6 && b_len > 1e-6;
    return UvTangentBasis(t_raw / max(t_len, 1e-6), b_raw / max(b_len, 1e-6), valid);
}

fn apply_tangent_normal(
    world_normal: vec3<f32>,
    basis: UvTangentBasis,
    tangent_normal: vec3<f32>,
) -> vec3<f32> {
    let n = normalize(world_normal);
    if (!basis.valid) {
        return n;
    }
    return normalize(basis.t * tangent_normal.x + basis.b * tangent_normal.y + n * tangent_normal.z);
}
