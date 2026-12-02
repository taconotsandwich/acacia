// shaders/debug/gizmo_line.wgsl - Instanced screen-space SDF line segments with anti-aliasing and patterns.

struct GizmoViewUniform {
    view_projection: mat4x4<f32>,
    viewport_size: vec2<f32>,
    inv_viewport: vec2<f32>,
};

@group(0) @binding(0) var<uniform> view: GizmoViewUniform;

struct LineInstanceInput {
    @location(0) a_arc: vec4<f32>,
    @location(1) b_arc: vec4<f32>,
    @location(2) color: vec4<f32>,
    @location(3) width_dash: vec2<f32>,
    @location(4) flags_mask: vec2<u32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) local_px: vec2<f32>,
    @location(2) dash_coord_px: f32,
    @location(3) params: vec4<f32>,
    @location(4) @interpolate(flat) style_flags: u32,
};

struct ReactiveOutput {
    @location(0) color: vec4<f32>,
    @location(1) reactive: vec4<f32>,
};

@vertex
fn vs_main(
    @builtin(vertex_index) vertex_index: u32,
    inst: LineInstanceInput,
) -> VertexOutput {
    var out: VertexOutput;
    var ca = view.view_projection * vec4<f32>(inst.a_arc.xyz, 1.0);
    var cb = view.view_projection * vec4<f32>(inst.b_arc.xyz, 1.0);
    var arc_a = inst.a_arc.w;
    var arc_b = inst.b_arc.w;

    if (ca.z < 0.0 && cb.z < 0.0) {
        out.clip_position = vec4<f32>(0.0, 0.0, 2.0, 1.0);
        return out;
    }
    if (ca.z < 0.0) {
        let t = clamp(-ca.z / max(cb.z - ca.z, 1e-6), 0.0, 1.0);
        ca = mix(ca, cb, t);
        arc_a = mix(arc_a, arc_b, t);
    } else if (cb.z < 0.0) {
        let t = clamp(-cb.z / max(ca.z - cb.z, 1e-6), 0.0, 1.0);
        cb = mix(cb, ca, t);
        arc_b = mix(arc_b, arc_a, t);
    }

    ca.w = max(ca.w, 1e-5);
    cb.w = max(cb.w, 1e-5);
    let ndc_a = ca.xyz / ca.w;
    let ndc_b = cb.xyz / cb.w;

    let vp = max(view.viewport_size, vec2<f32>(1.0, 1.0));
    let px_a = vec2<f32>((ndc_a.x * 0.5 + 0.5) * vp.x, (0.5 - ndc_a.y * 0.5) * vp.y);
    let px_b = vec2<f32>((ndc_b.x * 0.5 + 0.5) * vp.x, (0.5 - ndc_b.y * 0.5) * vp.y);
    let delta = px_b - px_a;
    let seg_len = length(delta);
    let dir = select(vec2<f32>(1.0, 0.0), delta / max(seg_len, 1e-5), seg_len > 1e-4);
    let perp = vec2<f32>(-dir.y, dir.x);

    var u = 0.0;
    var v = 0.0;
    switch (vertex_index % 6u) {
        case 0u: { u = 0.0; v = -1.0; }
        case 1u: { u = 1.0; v = -1.0; }
        case 2u: { u = 1.0; v = 1.0; }
        case 3u: { u = 0.0; v = -1.0; }
        case 4u: { u = 1.0; v = 1.0; }
        default: { u = 0.0; v = 1.0; }
    }

    let half_w = max(inst.width_dash.x, 0.25) * 0.5;
    let aa = 1.0;
    let pad_w = half_w + aa;
    let along = mix(-aa, seg_len + aa, u);
    let across = v * pad_w;
    let px = px_a + dir * along + perp * across;

    let out_ndc_x = px.x * view.inv_viewport.x * 2.0 - 1.0;
    let out_ndc_y = 1.0 - px.y * view.inv_viewport.y * 2.0;
    let zw = mix(vec2<f32>(ndc_a.z, ca.w), vec2<f32>(ndc_b.z, cb.w), u);
    out.clip_position = vec4<f32>(out_ndc_x * zw.y, out_ndc_y * zw.y, zw.x * zw.y, zw.y);

    let world_len = max(length(inst.b_arc.xyz - inst.a_arc.xyz), 1e-4);
    let px_per_world = clamp(seg_len / world_len, 0.5, 4096.0);
    let occ_alpha = f32((inst.flags_mask.x >> 16u) & 255u) / 255.0;

    out.color = inst.color;
    out.local_px = vec2<f32>(along, across);
    out.dash_coord_px = arc_a * px_per_world + along;
    out.params = vec4<f32>(half_w, seg_len, max(inst.width_dash.y, 1.0), occ_alpha);
    out.style_flags = inst.flags_mask.x;
    return out;
}

fn evaluate_line_color(in: VertexOutput, occluded: bool) -> vec4<f32> {
    let half_w = in.params.x;
    let seg_len = in.params.y;
    let period = in.params.z;

    let dx = max(0.0, max(-in.local_px.x, in.local_px.x - seg_len));
    let cap_dist = length(vec2<f32>(dx, abs(in.local_px.y))) - half_w;
    var cov = 1.0 - smoothstep(-0.75, 0.75, cap_dist);

    let line_style = (in.style_flags >> 2u) & 3u;
    if (line_style == 1u) {
        let phase = fract(in.dash_coord_px / period) * period;
        let dash_half = period * 0.30;
        let dash_dist = abs(phase - period * 0.5) - dash_half;
        cov *= 1.0 - smoothstep(-0.75, 0.75, dash_dist);
    } else if (line_style == 2u) {
        let dot_period = max(period * 0.6, 4.0);
        let phase = fract(in.dash_coord_px / dot_period) * dot_period - dot_period * 0.5;
        let dot_dist = length(vec2<f32>(phase, in.local_px.y)) - half_w;
        cov = min(cov, 1.0 - smoothstep(-0.75, 0.75, dot_dist));
    }

    var alpha = in.color.a * cov;
    if (occluded) {
        alpha *= in.params.w;
    }
    if (alpha <= 0.002) {
        discard;
    }
    return vec4<f32>(in.color.rgb, alpha);
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    return evaluate_line_color(in, false);
}

@fragment
fn fs_occluded(in: VertexOutput) -> @location(0) vec4<f32> {
    return evaluate_line_color(in, true);
}

@fragment
fn fs_reactive(in: VertexOutput) -> ReactiveOutput {
    let c = evaluate_line_color(in, false);
    return ReactiveOutput(c, vec4<f32>(1.0, 1.0, 1.0, c.a));
}

@fragment
fn fs_occluded_reactive(in: VertexOutput) -> ReactiveOutput {
    let c = evaluate_line_color(in, true);
    return ReactiveOutput(c, vec4<f32>(1.0, 1.0, 1.0, c.a));
}
