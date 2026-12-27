// ui/ui_shadow.wgsl - Box shadow rendering for UI elements

#import "ui_common.wgsl"

struct UIShadowInstance {
    position: vec2<f32>,
    size: vec2<f32>,
    color: vec4<f32>,
    shape_rect: vec4<f32>,
    shadow_radii: vec4<f32>,
    clip_rect: vec4<f32>,
    clip_radii: vec4<f32>,
    blur_radius: f32,
    inset: f32,
    has_clip_cutout: f32,
    _padding: f32,
}

@group(0) @binding(0) var<uniform> view: mat4x4<f32>;
@group(0) @binding(1) var<storage, read> instances: array<UIShadowInstance>;

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) layout_pos: vec2<f32>,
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
    out.layout_pos = world_pos;
    out.color = vec4<f32>(srgb_to_linear(inst.color.rgb), inst.color.a);
    out.instance_id = instance_id;
    return out;
}

// Abramowitz & Stegun 7.1.26 approximation for erf(x) (max error < 1.5e-7).
fn erf_approx(x: f32) -> f32 {
    let s = sign(x);
    let a = abs(x);
    let t = 1.0 / (1.0 + 0.3275911 * a);
    let poly = ((((1.061405429 * t - 1.453152027) * t + 1.421413741) * t - 0.284496736) * t + 0.254829592) * t;
    return s * (1.0 - poly * exp(-a * a));
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let inst = instances[in.instance_id];
    let is_inset = inst.inset > 0.5;
    let has_shape = inst.shape_rect.z > 0.0 && inst.shape_rect.w > 0.0;
    let p_dx = dpdx(in.layout_pos);
    let p_dy = dpdy(in.layout_pos);
    let shape_p = in.layout_pos - inst.shape_rect.xy;
    let shape_size = max(inst.shape_rect.zw, vec2<f32>(0.0));
    let d_shape = sdf_rounded_rect(shape_p, shape_size, inst.shadow_radii);
    let px_shape = rounded_rect_px(shape_p, shape_size, inst.shadow_radii, p_dx, p_dy);

    let clip_p = in.layout_pos - inst.clip_rect.xy;
    let clip_size = max(inst.clip_rect.zw, vec2<f32>(0.0));
    let d_clip = sdf_rounded_rect(clip_p, clip_size, inst.clip_radii);
    let px_clip = rounded_rect_px(clip_p, clip_size, inst.clip_radii, p_dx, p_dy);

    // Gaussian blur with sigma = blur_radius * 0.5 => sqrt(2) * sigma = blur_radius * 0.70710678.
    var shape_cov = 0.0;
    if !has_shape {
        shape_cov = select(0.0, 1.0, is_inset);
    } else if inst.blur_radius > 0.0 {
        let z = d_shape / max(inst.blur_radius * 0.70710678, 0.0001);
        let erf_val = erf_approx(z);
        shape_cov = select(0.5 * (1.0 - erf_val), 0.5 * (1.0 + erf_val), is_inset);
    } else {
        shape_cov = select(
            clamp(0.5 - d_shape / px_shape, 0.0, 1.0),
            clamp(0.5 + d_shape / px_shape, 0.0, 1.0),
            is_inset,
        );
    }

    // Outset shadows mask out the element's border-box interior; inset shadows
    // clip strictly inside the element's padding-box contour.
    var clip_cov = 1.0;
    if inst.has_clip_cutout > 0.5 {
        let has_clip = inst.clip_rect.z > 0.0 && inst.clip_rect.w > 0.0;
        let resolved_clip = select(
            clamp(0.5 + d_clip / px_clip, 0.0, 1.0),
            clamp(0.5 - d_clip / px_clip, 0.0, 1.0),
            is_inset,
        );
        clip_cov = select(select(1.0, 0.0, is_inset), resolved_clip, has_clip);
    }

    let alpha = shape_cov * clip_cov;
    return encode_target(vec4<f32>(in.color.rgb, in.color.a * alpha));
}
