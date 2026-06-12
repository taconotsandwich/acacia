// ui/ui_rect.wgsl - Axis-aligned rectangle rendering for UI elements

struct UiRectInstance {
    position: vec2<f32>,
    size: vec2<f32>,
    color: vec4<f32>,
    corner_radius: f32,
}

@group(0) @binding(0) var<uniform> view: mat4x4<f32>;
@group(0) @binding(1) var<storage, read> instances: array<UiRectInstance>;

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let cutoff = vec3<f32>(0.0031308);
    let srgb_lo = c * 12.92;
    let srgb_hi = 1.055 * pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(srgb_hi, srgb_lo, c <= cutoff);
}

override TARGET_NEEDS_SRGB_ENCODE: f32 = 0.0;

fn encode_target(color: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(
        select(color.rgb, linear_to_srgb(color.rgb), TARGET_NEEDS_SRGB_ENCODE > 0.5),
        color.a,
    );
}

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) size: vec2<f32>,
    @location(3) corner_radius: f32,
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

    var out: VertexOutput;
    out.clip_position = view * vec4<f32>(world_pos, 0.0, 1.0);
    out.uv = corner;
    out.color = inst.color;
    out.size = inst.size;
    out.corner_radius = inst.corner_radius;
    return out;
}

fn sdf_rounded_rect(uv: vec2<f32>, size: vec2<f32>, radius: f32) -> f32 {
    let half = size * 0.5;
    let r = min(radius, min(half.x, half.y));
    let p = abs(uv * size - half) - half + vec2<f32>(r);
    return length(max(p, vec2<f32>(0.0))) - r;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let d = sdf_rounded_rect(in.uv, in.size, in.corner_radius);
    let pixel_size = fwidth(d);
    let alpha = 1.0 - smoothstep(-pixel_size, pixel_size, d);
    return encode_target(vec4<f32>(in.color.rgb, in.color.a * alpha));
}
