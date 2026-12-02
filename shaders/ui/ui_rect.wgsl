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

struct UiRectInstance {
    position: vec2<f32>,
    size: vec2<f32>,
    color: vec4<f32>,
    corner_radii: vec4<f32>,
    border_widths: vec4<f32>,
}

@group(0) @binding(0) var<uniform> view: mat4x4<f32>;
@group(0) @binding(1) var<storage, read> instances: array<UiRectInstance>;

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) size: vec2<f32>,
    @location(3) corner_radii: vec4<f32>,
    @location(4) border_widths: vec4<f32>,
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
    out.size = inst.size;
    out.corner_radii = inst.corner_radii;
    out.border_widths = inst.border_widths;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let p = in.uv * in.size;
    let d_outer = sdf_rounded_rect(p, in.size, in.corner_radii);
    let px = max(fwidth(d_outer), 0.0001);
    // Linear coverage rather than smoothstep: for a pixel-aligned 1px-tall rect
    // the pixel centre sits at d = -0.5 with px ~ 1, which is full coverage.
    // smoothstep returns 0.8125 there, visibly dimming hairline elements.
    var alpha = clamp(0.5 - d_outer / px, 0.0, 1.0);

    let bw = in.border_widths; // [top, right, bottom, left]
    let inner_origin = vec2<f32>(bw.w, bw.x);
    let inner_size = vec2<f32>(
        max(in.size.x - bw.y - bw.w, 0.0),
        max(in.size.y - bw.x - bw.z, 0.0),
    );
    let inner_radii = vec4<f32>(
        max(in.corner_radii.x - max(bw.x, bw.w), 0.0),
        max(in.corner_radii.y - max(bw.x, bw.y), 0.0),
        max(in.corner_radii.z - max(bw.z, bw.y), 0.0),
        max(in.corner_radii.w - max(bw.z, bw.w), 0.0),
    );
    let d_inner = sdf_rounded_rect(p - inner_origin, inner_size, inner_radii);
    let px_i = max(fwidth(d_inner), 0.0001);
    let resolved_inner_alpha = clamp(0.5 - d_inner / px_i, 0.0, 1.0);
    let has_inner_rect = inner_size.x > 0.0 && inner_size.y > 0.0;
    let inner_alpha = select(0.0, resolved_inner_alpha, has_inner_rect);
    let border_alpha = alpha * (1.0 - inner_alpha);
    let has_border = bw.x + bw.y + bw.z + bw.w > 0.0;
    alpha = select(alpha, border_alpha, has_border);

    return encode_target(vec4<f32>(in.color.rgb, in.color.a * alpha));
}
