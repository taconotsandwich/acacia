// ui/ui_gradient.wgsl - analytic linear, radial and conic UI gradients from GPU stop buffers

#import "ui_common.wgsl"

struct UIGradientInstance {
    position: vec2<f32>,
    size: vec2<f32>,
    corner_radii: vec4<f32>,
    color: vec4<f32>,
    origin: vec2<f32>,
    extent: vec2<f32>,
    kind: u32,
    stop_start: u32,
    stop_count: u32,
    repeating: u32,
    color_space: u32,
    _pad0: u32,
    _pad1: u32,
    _pad2: u32,
}

@group(0) @binding(0) var<uniform> view: mat4x4<f32>;
@group(0) @binding(1) var<storage, read> instances: array<UIGradientInstance>;
@group(1) @binding(0) var<storage, read> gradient_stops: array<UIGradientStop>;

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) local_position: vec2<f32>,
    @location(1) @interpolate(flat) instance_id: u32,
}

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> VertexOutput {
    let instance_id = idx / 6u;
    let inst = instances[instance_id];
    let corner = quad_corner(idx);

    let world_pos = inst.position + corner * inst.size;
    var out: VertexOutput;
    out.clip_position = view * vec4<f32>(world_pos, 0.0, 1.0);
    out.local_position = corner * inst.size;
    out.instance_id = instance_id;
    return out;
}

fn sample_gradient_stops(along: f32, start: u32, count: u32, repeating: u32, color_space: u32) -> vec4<f32> {
    if count == 0u {
        return vec4<f32>(0.0);
    }
    let first = gradient_stops[start];
    if count == 1u {
        return vec4<f32>(srgb_to_linear(first.color.rgb), first.color.a);
    }
    let last = gradient_stops[start + count - 1u];
    var t = along;
    if repeating != 0u {
        let period = last.offset - first.offset;
        if period <= 1e-6 {
            return vec4<f32>(srgb_to_linear(last.color.rgb), last.color.a);
        }
        t = first.offset + fract((along - first.offset) / period) * period;
    } else {
        t = clamp(along, first.offset, last.offset);
    }
    if t < first.offset {
        return vec4<f32>(srgb_to_linear(first.color.rgb), first.color.a);
    }
    if t >= last.offset {
        return vec4<f32>(srgb_to_linear(last.color.rgb), last.color.a);
    }
    for (var i = 0u; i + 1u < count; i = i + 1u) {
        let s0 = gradient_stops[start + i];
        let s1 = gradient_stops[start + i + 1u];
        if t < s1.offset && s1.offset > s0.offset {
            let u = (t - s0.offset) / (s1.offset - s0.offset);
            return gradient_interpolate_linear(s0.color, s1.color, u, color_space);
        }
    }
    return vec4<f32>(srgb_to_linear(last.color.rgb), last.color.a);
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let inst = instances[in.instance_id];
    let p_dx = dpdx(in.local_position);
    let p_dy = dpdy(in.local_position);
    let d = sdf_rounded_rect(in.local_position, inst.size, inst.corner_radii);
    let px = rounded_rect_px(in.local_position, inst.size, inst.corner_radii, p_dx, p_dy);
    let coverage = clamp(0.5 - d / px, 0.0, 1.0);

    let along = gradient_position_along_line(in.local_position, inst.origin, inst.extent, inst.kind);
    let sample = sample_gradient_stops(along, inst.stop_start, inst.stop_count, inst.repeating, inst.color_space);
    let color = sample * inst.color;
    return encode_target(vec4<f32>(color.rgb, color.a * coverage));
}
