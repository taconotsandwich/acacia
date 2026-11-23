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
