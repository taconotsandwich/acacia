// RNM rotates the detail normal from +Z onto the base normal. Normalizing
// inputs lets a strength node feed it without changing the rotation's length.
pub(super) const BLEND: &str = r#"fn sg_normal_blend(base: vec3<f32>, detail: vec3<f32>) -> vec3<f32> {
    let a = normalize(base);
    let b = normalize(detail);
    let t = a + vec3<f32>(0.0, 0.0, 1.0);
    let u = b * vec3<f32>(-1.0, -1.0, 1.0);
    // At -Z, use the half-turn around X instead of dividing by zero.
    if (t.z <= 1e-6) {
        return vec3<f32>(b.x, -b.y, -b.z);
    }
    return normalize(t * (dot(t, u) / t.z) - u);
}
"#;

// Gram-Schmidt and tangent handedness match the built-in PBR mesh basis.
pub(super) const TANGENT_TO_WORLD: &str = r#"fn sg_tangent_to_world(in: VertexOutput, normal: vec3<f32>) -> vec3<f32> {
    let n = normalize(in.world_normal);
    let t = normalize(in.world_tangent.xyz - n * dot(n, in.world_tangent.xyz));
    let b = normalize(cross(n, t)) * in.world_tangent.w;
    return normalize(t * normal.x + b * normal.y + n * normal.z);
}
"#;

// The built-in PBR material's anisotropy tangent at an identity UV transform:
// the mesh tangent basis turns the rotated direction into the world, and
// Gram-Schmidt lays it in the shading normal's plane. A degenerate basis or
// direction gives the zero vector, which leaves the surface isotropic.
pub(super) const ANISOTROPY_TANGENT: &str = r#"fn sg_anisotropy_tangent(
    in: VertexOutput,
    normal: vec3<f32>,
    direction: vec2<f32>,
    rotation: f32,
) -> vec3<f32> {
    let basis = uv_tangent_basis_for(in.world_normal, in.world_tangent, vec2<f32>(1.0), 0.0);
    if (!basis.valid) {
        return vec3<f32>(0.0);
    }
    let c = cos(rotation);
    let s = sin(rotation);
    let turned = vec2<f32>(c * direction.x - s * direction.y, s * direction.x + c * direction.y);
    let along = basis.t * turned.x + basis.b * turned.y;
    let in_plane = along - normal * dot(normal, along);
    let len = length(in_plane);
    if (len <= 1e-4) {
        return vec3<f32>(0.0);
    }
    return in_plane / len;
}
"#;
