// ui/ui_text.wgsl - Glyph atlas text rendering for UI elements

struct UiTextInstance {
    position: vec2<f32>,
    size: vec2<f32>,
    uv_min: vec2<f32>,
    uv_max: vec2<f32>,
    color: vec4<f32>,
    // x = full SDF distance range in atlas texels (`0` for bitmap alpha glyphs).
    sdf_params: vec4<f32>,
}

@group(0) @binding(0) var<uniform> view: mat4x4<f32>;
@group(0) @binding(1) var<storage, read> instances: array<UiTextInstance>;
@group(1) @binding(0) var glyph_atlas: texture_2d<f32>;
@group(1) @binding(1) var atlas_sampler: sampler;

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let cutoff = vec3<f32>(0.0031308);
    let srgb_lo = c * 12.92;
    let srgb_hi = 1.055 * pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(srgb_hi, srgb_lo, c <= cutoff);
}

fn encode_target(color: vec4<f32>) -> vec4<f32> {
#ifdef TARGET_NEEDS_SRGB_ENCODE
    return vec4<f32>(
        linear_to_srgb(color.rgb),
        color.a,
    );
#else
    return color;
#endif
}

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) sdf_px_range: f32,
}

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> VertexOutput {
    let instance_id = idx / 6u;
    let vertex_id = idx % 6u;
    let inst = instances[instance_id];

    var corner: vec2<f32>;
    switch vertex_id {
        case 0u: { corner = vec2<f32>(0.0, 0.0); }
        case 1u: { corner = vec2<f32>(1.0, 0.0); }
        case 2u: { corner = vec2<f32>(0.0, 1.0); }
        case 3u: { corner = vec2<f32>(1.0, 0.0); }
        case 4u: { corner = vec2<f32>(1.0, 1.0); }
        default: { corner = vec2<f32>(0.0, 1.0); }
    }

    let world_pos = inst.position + corner * inst.size;
    let uv = mix(inst.uv_min, inst.uv_max, corner);

    var out: VertexOutput;
    out.clip_position = view * vec4<f32>(world_pos, 0.0, 1.0);
    out.uv = uv;
    out.color = inst.color;
    out.sdf_px_range = inst.sdf_params.x;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    // Evaluate UV derivatives in uniform control flow before branching on mode.
    let atlas_dims = vec2<f32>(textureDimensions(glyph_atlas));
    let atlas_dx = dpdx(in.uv) * atlas_dims;
    let atlas_dy = dpdy(in.uv) * atlas_dims;
    let sample = textureSample(glyph_atlas, atlas_sampler, in.uv).r;
    var alpha: f32;
    if (in.sdf_px_range > 0.0) {
        let atlas_px_per_screen_px = max(0.5 * (length(atlas_dx) + length(atlas_dy)), 1e-4);
        let screen_px_range = max(in.sdf_px_range / atlas_px_per_screen_px, 1.0);
        let dist = screen_px_range * (sample - 0.5);
        alpha = clamp(dist + 0.5, 0.0, 1.0);
    } else {
        alpha = sample;
    }
    // The UI pipeline uses straight-alpha blending; coverage belongs only in alpha.
    return encode_target(vec4<f32>(in.color.rgb, in.color.a * alpha));
}
