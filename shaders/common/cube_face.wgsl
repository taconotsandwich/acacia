// common/cube_face.wgsl - Where the texels of a cube point. The faces are in
// the order cube textures sample them: 0 = +X, 1 = -X, 2 = +Y, 3 = -Y,
// 4 = +Z, 5 = -Z; across each face u runs right and v down.

// The unit direction through `uv`, from -1 to 1 across `face`.
fn cube_face_direction(face: u32, uv: vec2<f32>) -> vec3<f32> {
    let s = uv.x;
    let t = uv.y;
    switch face {
        case 0u: { return normalize(vec3<f32>(1.0, -t, -s)); }
        case 1u: { return normalize(vec3<f32>(-1.0, -t, s)); }
        case 2u: { return normalize(vec3<f32>(s, 1.0, t)); }
        case 3u: { return normalize(vec3<f32>(s, -1.0, -t)); }
        case 4u: { return normalize(vec3<f32>(s, -t, 1.0)); }
        default: { return normalize(vec3<f32>(-s, -t, -1.0)); }
    }
}

// The unit direction through the centre of `texel` on `face` of a cube
// `size` texels across.
fn cube_texel_direction(face: u32, texel: vec2<u32>, size: u32) -> vec3<f32> {
    let uv = (vec2<f32>(texel) + 0.5) / f32(size) * 2.0 - 1.0;
    return cube_face_direction(face, uv);
}
