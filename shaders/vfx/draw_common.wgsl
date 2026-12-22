// vfx/draw_common.wgsl - Shared uniforms, billboard/mesh transforms, and blend fragment entries

struct ViewUniform {
    view_projection: mat4x4<f32>,
    // Camera world-space basis. `.xyz` used; `.w` is padding.
    camera_right: vec4<f32>,
    camera_up: vec4<f32>,
    // Reserved. The GPU billboard shares this uniform and its layout.
    params: vec4<f32>,
};

struct DrawUniform {
    // x = stretch length scale, y = stretch velocity scale, z = 1 for a
    // stretched billboard (0 otherwise), w reserved.
    stretch: vec4<f32>,
};

@group(0) @binding(0) var<uniform> view: ViewUniform;
@group(1) @binding(0) var particle_texture: texture_2d<f32>;
@group(1) @binding(1) var particle_sampler: sampler;
@group(2) @binding(0) var<uniform> draw: DrawUniform;

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) tint: vec4<f32>,
};

// `rotation` turns the quad in the billboard's frame: local X along the
// camera's right, local Y toward the viewer and local Z along the camera's
// down, so a turn about +Y rolls the quad in the view plane.
fn billboard_offset(
    corner: vec2<f32>,
    size: f32,
    rotation: vec4<f32>,
    velocity: vec3<f32>,
) -> vec3<f32> {
    let centered = corner - vec2<f32>(0.5, 0.5);
    let right = view.camera_right.xyz;
    let up = view.camera_up.xyz;
    if (draw.stretch.z > 0.5) {
        let planar = vec2<f32>(dot(velocity, right), dot(velocity, up));
        let planar_length = length(planar);
        var along = up;
        var across = right;
        if (planar_length > 1e-6) {
            let direction = planar / planar_length;
            along = right * direction.x + up * direction.y;
            across = right * direction.y - up * direction.x;
        }
        let extent = size * (draw.stretch.x + length(velocity) * draw.stretch.y);
        return across * (centered.x * size) + along * (centered.y * extent);
    }
    let turned = quat_rotate(rotation, vec3<f32>(centered.x, 0.0, -centered.y));
    let toward = cross(right, up);
    return (right * turned.x + toward * turned.y - up * turned.z) * size;
}

// A mesh vertex at `position`, scaled by `size` and turned by `rotation`.
fn mesh_particle_offset(position: vec3<f32>, size: f32, rotation: vec4<f32>) -> vec3<f32> {
    return quat_rotate(rotation, position * size);
}

// Alpha and Additive: the texture modulated by the straight-alpha tint.
@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let sampled = textureSample(particle_texture, particle_sampler, in.uv);
    return sampled * in.tint;
}

// Premultiplied: the texture is already premultiplied, so only the tint is
// premultiplied before the two multiply (blend: One, OneMinusSrcAlpha).
@fragment
fn fs_premultiplied(in: VertexOutput) -> @location(0) vec4<f32> {
    let sampled = textureSample(particle_texture, particle_sampler, in.uv);
    let tint = vec4<f32>(in.tint.rgb * in.tint.a, in.tint.a);
    return sampled * tint;
}

// Multiply: with blend (Dst, OneMinusSrcAlpha) this gives
// `dst * mix(1, color, alpha)`, so transparent texels leave the scene as is.
@fragment
fn fs_multiply(in: VertexOutput) -> @location(0) vec4<f32> {
    let color = textureSample(particle_texture, particle_sampler, in.uv) * in.tint;
    return vec4<f32>(color.rgb * color.a, color.a);
}
