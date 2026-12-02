// shaders/debug/gizmo_marker.wgsl - Billboarded screen-space SDF markers (dot, ring, diamond, cross, square).

struct GizmoViewUniform {
    view_projection: mat4x4<f32>,
    viewport_size: vec2<f32>,
    inv_viewport: vec2<f32>,
};

@group(0) @binding(0) var<uniform> view: GizmoViewUniform;

struct MarkerInstanceInput {
    @location(0) pos_size: vec4<f32>,
    @location(1) color: vec4<f32>,
    @location(2) shape_flags: vec4<u32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) local_px: vec2<f32>,
    @location(2) radius_px: f32,
    @location(3) occluded_alpha: f32,
    @location(4) @interpolate(flat) shape: u32,
};

struct ReactiveOutput {
    @location(0) color: vec4<f32>,
    @location(1) reactive: vec4<f32>,
};

@vertex
fn vs_main(
    @builtin(vertex_index) vertex_index: u32,
    inst: MarkerInstanceInput,
) -> VertexOutput {
    var out: VertexOutput;
    let clip = view.view_projection * vec4<f32>(inst.pos_size.xyz, 1.0);
    if (clip.w <= 1e-5 || clip.z < 0.0) {
        out.clip_position = vec4<f32>(0.0, 0.0, 2.0, 1.0);
        return out;
    }

    var q = vec2<f32>(0.0, 0.0);
    switch (vertex_index % 6u) {
        case 0u: { q = vec2<f32>(-1.0, -1.0); }
        case 1u: { q = vec2<f32>(1.0, -1.0); }
        case 2u: { q = vec2<f32>(1.0, 1.0); }
        case 3u: { q = vec2<f32>(-1.0, -1.0); }
        case 4u: { q = vec2<f32>(1.0, 1.0); }
        default: { q = vec2<f32>(-1.0, 1.0); }
    }

    let radius = max(inst.pos_size.w, 1.0) * 0.5;
    let pad = radius + 1.5;
    let offset_px = q * pad;
    let ndc = clip.xyz / clip.w;
    let out_ndc_x = ndc.x + offset_px.x * view.inv_viewport.x * 2.0;
    let out_ndc_y = ndc.y - offset_px.y * view.inv_viewport.y * 2.0;

    out.clip_position = vec4<f32>(out_ndc_x * clip.w, out_ndc_y * clip.w, ndc.z * clip.w, clip.w);
    out.color = inst.color;
    out.local_px = offset_px;
    out.radius_px = radius;
    out.occluded_alpha = f32((inst.shape_flags.y >> 16u) & 255u) / 255.0;
    out.shape = inst.shape_flags.x;
    return out;
}

fn evaluate_marker_color(in: VertexOutput, occluded: bool) -> vec4<f32> {
    let p = in.local_px;
    let r = in.radius_px;
    let stroke = max(r * 0.28, 1.1);
    var dist = length(p) - r;

    switch (in.shape) {
        case 1u: {
            dist = abs(length(p) - (r - stroke * 0.5)) - stroke * 0.5;
        }
        case 2u: {
            dist = (abs(p.x) + abs(p.y)) * 0.70710678 - r;
        }
        case 3u: {
            let h = max(r * 0.22, 0.9);
            let a = max(abs(p.x) - h, abs(p.y) - r);
            let b = max(abs(p.y) - h, abs(p.x) - r);
            dist = min(a, b);
        }
        case 4u: {
            dist = max(abs(p.x), abs(p.y)) - r;
        }
        case 5u: {
            let box_d = max(abs(p.x), abs(p.y)) - (r - stroke * 0.5);
            dist = abs(box_d) - stroke * 0.5;
        }
        default: {}
    }

    let cov = 1.0 - smoothstep(-0.75, 0.75, dist);
    var alpha = in.color.a * cov;
    if (occluded) {
        alpha *= in.occluded_alpha;
    }
    if (alpha <= 0.002) {
        discard;
    }
    return vec4<f32>(in.color.rgb, alpha);
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    return evaluate_marker_color(in, false);
}

@fragment
fn fs_occluded(in: VertexOutput) -> @location(0) vec4<f32> {
    return evaluate_marker_color(in, true);
}

@fragment
fn fs_reactive(in: VertexOutput) -> ReactiveOutput {
    let c = evaluate_marker_color(in, false);
    return ReactiveOutput(c, vec4<f32>(1.0, 1.0, 1.0, c.a));
}

@fragment
fn fs_occluded_reactive(in: VertexOutput) -> ReactiveOutput {
    let c = evaluate_marker_color(in, true);
    return ReactiveOutput(c, vec4<f32>(1.0, 1.0, 1.0, c.a));
}
