// ui/ui_rect.wgsl - Axis-aligned rectangle rendering for UI elements
//
// One instance renders either a rounded-rect fill or a border ring:
//   - fill : all border_widths are zero -> fill the outer rounded rect.
//   - ring : any border_width is non-zero -> paint the annulus between the
//            outer rounded rect and an inner rounded rect inset per side by
//            border_widths, leaving the interior untouched so a transparent
//            element keeps its transparent centre.
// corner_radii is [top_left, top_right, bottom_right, bottom_left];
// border_widths is [top, right, bottom, left].

#import "ui_common.wgsl"

struct UIRectInstance {
    position: vec2<f32>,
    size: vec2<f32>,
    color: vec4<f32>,
    corner_radii: vec4<f32>,
    border_widths: vec4<f32>,
    border_colors: array<vec4<f32>, 4>,
    border_styles: vec4<u32>,
}

const BORDER_SOLID: u32 = 0u;
const BORDER_DOTTED: u32 = 1u;
const BORDER_DASHED: u32 = 2u;
const BORDER_DOUBLE: u32 = 3u;
const BORDER_NONE: u32 = 4u;

@group(0) @binding(0) var<uniform> view: mat4x4<f32>;
@group(0) @binding(1) var<storage, read> instances: array<UIRectInstance>;

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) @interpolate(flat) instance_id: u32,
}

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> VertexOutput {
    let instance_id = idx / 6u;
    let inst = instances[instance_id];
    let corner = quad_corner(idx);

    let world_pos = inst.position + corner * inst.size;

    var out: VertexOutput;
    out.clip_position = view * vec4<f32>(world_pos, 0.0, 1.0);
    out.uv = corner;
    out.color = vec4<f32>(srgb_to_linear(inst.color.rgb), inst.color.a);
    out.instance_id = instance_id;
    return out;
}

fn side_linear_color(inst: UIRectInstance, side: u32) -> vec4<f32> {
    let c = inst.border_colors[side];
    return vec4<f32>(srgb_to_linear(c.rgb), c.a);
}

// Map border side (0=top, 1=right, 2=bottom, 3=left) into a canonical top-edge
// frame and return (arc_s, radial_offset, side_length, side_width).
fn side_arc_coords(
    side: u32,
    p: vec2<f32>,
    size: vec2<f32>,
    radii: vec4<f32>,
    bw: vec4<f32>,
    d_outer: f32,
) -> vec4<f32> {
    var px_s = p.x;
    var py_s = p.y;
    var span = size.x;
    var r_start = radii.x;
    var r_end = radii.y;
    var w_cur = bw.x;
    var w_prev = bw.w;
    var w_next = bw.y;
    if side == 1u {
        px_s = p.y;
        py_s = size.x - p.x;
        span = size.y;
        r_start = radii.y;
        r_end = radii.z;
        w_cur = bw.y;
        w_prev = bw.x;
        w_next = bw.z;
    } else if side == 2u {
        px_s = p.x;
        py_s = size.y - p.y;
        span = size.x;
        r_start = radii.w;
        r_end = radii.z;
        w_cur = bw.z;
        w_prev = bw.w;
        w_next = bw.y;
    } else if side == 3u {
        px_s = p.y;
        py_s = p.x;
        span = size.y;
        r_start = radii.x;
        r_end = radii.w;
        w_cur = bw.w;
        w_prev = bw.x;
        w_next = bw.z;
    }
    let half_span = 0.5 * span;
    r_start = clamp(r_start, 0.0, half_span);
    r_end = clamp(r_end, 0.0, half_span);
    let len_straight = max(span - r_start - r_end, 0.0);

    let phi_start = atan2(w_cur, w_prev);
    let phi_end = atan2(w_cur, w_next);
    let r_mid_start = max(r_start - 0.5 * w_cur, 0.0);
    let r_mid_end = max(r_end - 0.5 * w_cur, 0.0);
    let arc_start = select(0.0, r_mid_start * phi_start, r_start > 0.0);
    let arc_end = select(0.0, r_mid_end * phi_end, r_end > 0.0);
    let total_len = arc_start + len_straight + arc_end;

    var s = arc_start + clamp(px_s - r_start, 0.0, len_straight);
    if r_start > 0.0 && px_s < r_start {
        let theta = min(atan2(r_start - px_s, max(r_start - py_s, 0.0)), phi_start);
        s = r_mid_start * (phi_start - theta);
    } else if r_end > 0.0 && px_s > span - r_end {
        let theta = min(atan2(px_s - (span - r_end), max(r_end - py_s, 0.0)), phi_end);
        s = arc_start + len_straight + r_mid_end * theta;
    }
    let radial_offset = (-d_outer) - 0.5 * w_cur;
    return vec4<f32>(s, radial_offset, total_len, w_cur);
}

fn side_pattern_alpha(
    side: u32,
    style: u32,
    p: vec2<f32>,
    size: vec2<f32>,
    radii: vec4<f32>,
    bw: vec4<f32>,
    d_outer: f32,
    d_inner: f32,
    px: f32,
) -> f32 {
    if style == BORDER_SOLID {
        return 1.0;
    }
    if style >= BORDER_NONE {
        return 0.0;
    }
    if style == BORDER_DOUBLE {
        let d_from_outer = -d_outer;
        let span = max(d_from_outer + d_inner, 1e-5);
        if span < 2.5 * px {
            return 1.0;
        }
        let third = span / 3.0;
        let outer_cov = clamp(0.5 + (third - d_from_outer) / px, 0.0, 1.0);
        let inner_cov = clamp(0.5 + (third - d_inner) / px, 0.0, 1.0);
        return max(outer_cov, inner_cov);
    }
    let arc = side_arc_coords(side, p, size, radii, bw, d_outer);
    let s = arc.x;
    let radial = arc.y;
    let total_len = arc.z;
    let w = arc.w;
    if w <= 0.0 || total_len <= 0.0 {
        return 0.0;
    }
    if style == BORDER_DOTTED {
        let radius = 0.5 * w;
        if total_len <= w {
            let d_dot = length(vec2<f32>(s - 0.5 * total_len, radial)) - radius;
            return clamp(0.5 - d_dot / px, 0.0, 1.0);
        }
        let n_gaps = max(round((total_len - w) / (2.0 * w)), 1.0);
        let step = (total_len - w) / n_gaps;
        let idx = clamp(round((s - radius) / step), 0.0, n_gaps);
        let center_s = radius + idx * step;
        let d_dot = length(vec2<f32>(s - center_s, radial)) - radius;
        return clamp(0.5 - d_dot / px, 0.0, 1.0);
    }
    // BORDER_DASHED: symmetric 3:2 dash-to-gap cycle anchored cleanly at corners.
    let dash_target = max(3.0 * w, 2.0);
    let gap_target = max(2.0 * w, 1.0);
    if total_len <= dash_target {
        return 1.0;
    }
    let n_dashes = max(round((total_len + gap_target) / (dash_target + gap_target)), 2.0);
    let unit = total_len / (n_dashes * 5.0 - 2.0);
    let dash = 3.0 * unit;
    let gap = 2.0 * unit;
    let period = 5.0 * unit;
    let s_mid = clamp(s, 0.5 * dash, max(total_len - 0.5 * dash, 0.5 * dash));
    let shifted = s_mid + 0.5 * gap;
    let phase = (shifted - floor(shifted / period) * period) - 0.5 * period;
    let d_dash = abs(phase) - 0.5 * dash;
    return clamp(0.5 - d_dash / px, 0.0, 1.0);
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let inst = instances[in.instance_id];
    let size = inst.size;
    let corner_radii = inst.corner_radii;
    let bw = inst.border_widths; // [top, right, bottom, left]

    let p = in.uv * size;
    let p_dx = dpdx(p);
    let p_dy = dpdy(p);
    let fw = max(vec2<f32>(fwidth(p.x), fwidth(p.y)), vec2<f32>(1e-4));
    let avg_px = 0.5 * (fw.x + fw.y);

    let d_outer = sdf_rounded_rect(p, size, corner_radii);
    let px = rounded_rect_px(p, size, corner_radii, p_dx, p_dy);
    // Linear coverage rather than smoothstep: for a pixel-aligned 1px-tall rect
    // the pixel centre sits at d = -0.5 with px ~ 1, which is full coverage.
    // smoothstep returns 0.8125 there, visibly dimming hairline elements.
    let outer_alpha = clamp(0.5 - d_outer / px, 0.0, 1.0);

    let inner_origin = vec2<f32>(bw.w, bw.x);
    let inner_size = vec2<f32>(
        max(size.x - bw.y - bw.w, 0.0),
        max(size.y - bw.x - bw.z, 0.0),
    );
    let inner_radii = vec4<f32>(
        max(corner_radii.x - max(bw.x, bw.w), 0.0),
        max(corner_radii.y - max(bw.x, bw.y), 0.0),
        max(corner_radii.z - max(bw.z, bw.y), 0.0),
        max(corner_radii.w - max(bw.z, bw.w), 0.0),
    );
    let d_inner = sdf_rounded_rect(p - inner_origin, inner_size, inner_radii);
    let px_i = rounded_rect_px(p - inner_origin, inner_size, inner_radii, p_dx, p_dy);
    let resolved_inner_alpha = clamp(0.5 - d_inner / px_i, 0.0, 1.0);
    let has_inner_rect = inner_size.x > 0.0 && inner_size.y > 0.0;
    let inner_alpha = select(0.0, resolved_inner_alpha, has_inner_rect);
    let ring_alpha = outer_alpha * (1.0 - inner_alpha);

    let has_border = bw.x + bw.y + bw.z + bw.w > 0.0;
    if !has_border {
        return encode_target(vec4<f32>(in.color.rgb, in.color.a * outer_alpha));
    }

    // Fast path for legacy uniform solid rings: exact match with prior output.
    let styles = inst.border_styles;
    let uniform_solid = all(styles == vec4<u32>(BORDER_SOLID))
        && all(inst.border_colors[0] == inst.border_colors[1])
        && all(inst.border_colors[0] == inst.border_colors[2])
        && all(inst.border_colors[0] == inst.border_colors[3]);
    if uniform_solid {
        let c = side_linear_color(inst, 0u);
        return encode_target(vec4<f32>(c.rgb, c.a * ring_alpha));
    }

    // Normalized edge depths identify which side claims each pixel and trace
    // clean diagonal corner miters between adjacent border widths.
    var d_sides = array<f32, 4>(
        select(1e9, p.y / bw.x, bw.x > 0.0),
        select(1e9, (size.x - p.x) / bw.y, bw.y > 0.0),
        select(1e9, (size.y - p.y) / bw.z, bw.z > 0.0),
        select(1e9, p.x / bw.w, bw.w > 0.0),
    );
    var g_sides = array<vec2<f32>, 4>(
        select(vec2<f32>(0.0), vec2<f32>(0.0, 1.0 / bw.x), bw.x > 0.0),
        select(vec2<f32>(0.0), vec2<f32>(-1.0 / bw.y, 0.0), bw.y > 0.0),
        select(vec2<f32>(0.0), vec2<f32>(0.0, -1.0 / bw.z), bw.z > 0.0),
        select(vec2<f32>(0.0), vec2<f32>(1.0 / bw.w, 0.0), bw.w > 0.0),
    );

    var side_a = 0u;
    var d_min = 1e10;
    var side_b = 0u;
    var d_sec = 1e10;
    for (var i = 0u; i < 4u; i = i + 1u) {
        let d_cur = d_sides[i];
        if d_cur < d_min {
            d_sec = d_min;
            side_b = side_a;
            d_min = d_cur;
            side_a = i;
        } else if d_cur < d_sec {
            d_sec = d_cur;
            side_b = i;
        }
    }

    let col_a = side_linear_color(inst, side_a);
    let pat_a = side_pattern_alpha(side_a, styles[side_a], p, size, corner_radii, bw, d_outer, d_inner, avg_px);
    var cov_a = col_a.a * pat_a;
    var out_rgb = col_a.rgb;
    var out_alpha = cov_a;

    if d_sec < 1e8 {
        let seam_scale = length((g_sides[side_b] - g_sides[side_a]) * fw);
        let seam_px = select(10.0, (d_sec - d_min) / seam_scale, seam_scale > 1e-5);
        let t_blend = clamp(0.5 - seam_px, 0.0, 1.0);
        if t_blend > 0.0 {
            let col_b = side_linear_color(inst, side_b);
            let pat_b = side_pattern_alpha(side_b, styles[side_b], p, size, corner_radii, bw, d_outer, d_inner, avg_px);
            let cov_b = col_b.a * pat_b;
            out_alpha = mix(cov_a, cov_b, t_blend);
            let premul = mix(col_a.rgb * cov_a, col_b.rgb * cov_b, t_blend);
            out_rgb = select(vec3<f32>(0.0), premul / max(out_alpha, 1e-6), out_alpha > 1e-6);
        }
    }

    return encode_target(vec4<f32>(out_rgb, out_alpha * ring_alpha));
}
