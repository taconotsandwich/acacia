// CPU particle billboard shader.
//
// Mirrors the structure of acacia-render2d's `sprite.wgsl`:
//   Vertex slot 0 = shared unit quad (corner in [0, 1], uv in [0, 1]).
//   Vertex slot 1 = per-instance ParticleInstance3D (see src/instance.rs).
//   Group 0 binding 0 = view uniform (view-projection + camera basis).
//   Group 1 binding 0 = particle texture, binding 1 = sampler.
//   Group 2 binding 0 = the drawing emitter's draw uniform (dynamic offset).
//
// The vertex stage expands the unit quad into a camera-facing billboard using
// the instance world-space `position` + `size` + screen-space `rotation` and
// the camera `right` / `up` world-space basis vectors carried in the view
// uniform. This is the proven "face the camera" construction: the quad spans
// `right * x + up * y` around the particle center, so it always presents flat
// to the viewer regardless of camera orientation.
//
// A stretched billboard (draw.stretch.z > 0) replaces the quad's up axis with
// the particle's velocity projected onto the camera plane and lengthens it to
// `size * (length_scale + speed * velocity_scale)`. Its rotation is ignored,
// since the velocity already orients it.
//
// One fragment entry point per blend mode: the pipeline's blend state and the
// fragment output together give each mode its documented equation.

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

struct VertexInput {
    // Slot 0: unit quad.
    @location(0) corner: vec2<f32>,
    @location(1) uv: vec2<f32>,
    // Slot 1: per-instance.
    @location(2) position: vec3<f32>,
    @location(3) size: f32,
    @location(4) color: u32,
    @location(5) rotation: f32,
    @location(6) uv_rect: vec4<f32>,
    @location(8) velocity: vec3<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) tint: vec4<f32>,
};

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    // Map the [0, 1] unit-quad corner to a centered [-0.5, 0.5] offset so the
    // billboard is centered on the particle position.
    let centered = in.corner - vec2<f32>(0.5, 0.5);

    let right = view.camera_right.xyz;
    let up = view.camera_up.xyz;
    var offset: vec3<f32>;
    if (draw.stretch.z > 0.5) {
        // Lengthen along the velocity as the camera sees it; a particle moving
        // straight at the camera (or not at all) keeps the camera's up axis.
        let planar = vec2<f32>(dot(in.velocity, right), dot(in.velocity, up));
        let planar_length = length(planar);
        var along = up;
        var across = right;
        if (planar_length > 1e-6) {
            let direction = planar / planar_length;
            along = right * direction.x + up * direction.y;
            across = right * direction.y - up * direction.x;
        }
        let extent = in.size * (draw.stretch.x + length(in.velocity) * draw.stretch.y);
        offset = across * (centered.x * in.size) + along * (centered.y * extent);
    } else {
        // Apply the per-particle screen-space roll. Positive rotation is CCW.
        let cos_r = cos(in.rotation);
        let sin_r = sin(in.rotation);
        let rotated = vec2<f32>(
            centered.x * cos_r - centered.y * sin_r,
            centered.x * sin_r + centered.y * cos_r,
        );
        // `size` is the full quad edge length in world units; `centered` spans
        // [-0.5, 0.5] so the quad is exactly `size` across.
        offset = right * (rotated.x * in.size) + up * (rotated.y * in.size);
    }
    let world_pos = in.position + offset;

    let clip = view.view_projection * vec4<f32>(world_pos, 1.0);

    // UV: walk from the rect's (u0, v0) to (u1, v1) across the quad.
    let uv = mix(in.uv_rect.xy, in.uv_rect.zw, in.uv);

    var out: VertexOutput;
    out.clip_position = clip;
    out.uv = uv;
    // Instance color is packed RGBA8 with R in the low byte; unpack4x8unorm
    // reads x = low byte, matching the CPU `pack_color`.
    out.tint = unpack4x8unorm(in.color);
    return out;
}

// Geometry vertex stream shared by the two modes that build their own
// triangles instead of expanding the unit quad:
//   Vertex slot 0 = CPU-built VfxGeometryVertex (see src/geometry.rs).
//   Vertex slot 1 = the same per-instance ParticleInstance3D as vs_main.
// Trail ribbons bind ONE identity instance, because their vertices are already
// world-space; mesh instancing binds the emitter's real instance buffer and
// places one mesh-local copy per particle.
struct GeometryVertexInput {
    // Slot 0: CPU-built geometry. Location 7 keeps clear of the instance block.
    @location(0) position: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(7) color: vec4<f32>,
    // Slot 1: per-instance.
    @location(2) instance_position: vec3<f32>,
    @location(3) size: f32,
    @location(4) instance_color: u32,
    @location(5) rotation: f32,
    @location(6) uv_rect: vec4<f32>,
};

@vertex
fn vs_geometry(in: GeometryVertexInput) -> VertexOutput {
    // Scale, yaw about world +Y, then translate. A scalar per-particle
    // rotation has no meaning as a full orientation, and yaw is the reading
    // that keeps scattered meshes standing upright. The identity instance
    // (position 0, size 1, rotation 0, white) leaves world-space ribbon
    // vertices exactly where the CPU placed them.
    let scaled = in.position * in.size;
    let cos_r = cos(in.rotation);
    let sin_r = sin(in.rotation);
    let rotated = vec3<f32>(
        scaled.x * cos_r + scaled.z * sin_r,
        scaled.y,
        -scaled.x * sin_r + scaled.z * cos_r,
    );
    let world_pos = in.instance_position + rotated;

    var out: VertexOutput;
    out.clip_position = view.view_projection * vec4<f32>(world_pos, 1.0);
    out.uv = mix(in.uv_rect.xy, in.uv_rect.zw, in.uv);
    // Vertex color carries the ribbon's per-sample taper (or the mesh's own
    // vertex color); the instance color carries the emitter's tint.
    out.tint = unpack4x8unorm(in.instance_color) * in.color;
    return out;
}

// Alpha and Additive: the texture modulated by the straight-alpha tint. The
// default particle texture is 1x1 white, so an emitter without a texture
// renders solid-colored billboards (color * 1).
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
