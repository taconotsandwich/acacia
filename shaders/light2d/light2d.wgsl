// light2d/light2d.wgsl — Fullscreen 2D ambient + directional lighting pass.
//
// Both vs_main and fs_main live here so they can be loaded as a single
// wgpu::ShaderModule, following the convention in `shaders/post/`.
//
// Bindings:
//   group(0) binding(0) — sprite_color texture (sampled)
//   group(0) binding(1) — sprite_color sampler (shared with normal)
//   group(0) binding(2) — sprite_normal texture (sampled)
//   group(1) binding(0) — LightBuffer2D storage buffer (read-only)
//
// Types inlined here; must stay in sync with `GpuLight2D` in
// `crates/acacia-light2d/src/light_buffer.rs` and `shaders/light2d/types.wgsl`.

// -- 2D light types --------------------------------------------------------

const LIGHT_2D_TYPE_AMBIENT: f32 = 0.0;
const LIGHT_2D_TYPE_DIRECTIONAL: f32 = 1.0;
const LIGHT_2D_TYPE_POINT: f32 = 2.0;

struct GpuLight2D {
    position_range:  vec4<f32>,
    direction_type:  vec4<f32>,
    color_intensity: vec4<f32>,
    spot_angles:     vec4<f32>,
};

struct LightBuffer2D {
    count: u32,
    _pad0: u32,
    _pad1: u32,
    _pad2: u32,
    lights: array<GpuLight2D, 256>,
};

// -- Bindings --------------------------------------------------------------

@group(0) @binding(0) var sprite_color_texture: texture_2d<f32>;
@group(0) @binding(1) var sprite_color_sampler: sampler;
@group(0) @binding(2) var sprite_normal_texture: texture_2d<f32>;

@group(1) @binding(0) var<storage, read> light_buffer: LightBuffer2D;

// -- Vertex stage ----------------------------------------------------------

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32) -> VertexOutput {
    var out: VertexOutput;
    let x = f32(i32(vertex_index & 1u) * 4 - 1);
    let y = f32(i32(vertex_index & 2u) * 2 - 1);
    out.position = vec4<f32>(x, y, 0.0, 1.0);
    out.uv = vec2<f32>((x + 1.0) * 0.5, (1.0 - y) * 0.5);
    return out;
}

// -- Fragment stage --------------------------------------------------------

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let sprite = textureSample(sprite_color_texture, sprite_color_sampler, in.uv);
    // sprite_normal is `Rgba16Float`: the sprite shader writes the normalized
    // view-space normal directly. Re-normalize to absorb any minor precision
    // loss across the attachment + sampler.
    let normal_sample = textureSample(sprite_normal_texture, sprite_color_sampler, in.uv);
    let view_normal = normalize(normal_sample.xyz);

    var lit = vec3<f32>(0.0, 0.0, 0.0);

    let count = light_buffer.count;
    for (var i: u32 = 0u; i < count; i++) {
        let light = light_buffer.lights[i];
        let light_type = light.direction_type.w;
        let color = light.color_intensity.xyz;
        let intensity = light.color_intensity.w;

        if light_type == LIGHT_2D_TYPE_AMBIENT {
            // Ambient: uniform additive tint over the sprite color.
            lit += sprite.rgb * color * intensity;
        } else if light_type == LIGHT_2D_TYPE_DIRECTIONAL {
            // Directional: dot product with per-pixel view-space normal. The
            // light's `direction_type.xy` is the direction the light travels;
            // surface lit normal points *toward* the source, so flip the
            // sign. Lift to 3D with z = 1 (light comes "from above" the 2D
            // plane, toward the viewer) so a flat sprite normal (0, 0, 1)
            // still receives directional contribution and normal-mapped
            // sprites get a meaningful directional gradient.
            let light_dir_3d = normalize(vec3<f32>(-light.direction_type.x,
                                                  -light.direction_type.y,
                                                  1.0));
            let n_dot_l = max(dot(view_normal, light_dir_3d), 0.0);
            lit += sprite.rgb * color * intensity * n_dot_l;
        }
        // LIGHT_2D_TYPE_POINT handled in Phase 4.
    }

    return vec4<f32>(lit, sprite.a);
}
