// Stable public UI material-shader ABI (`@acacia/ui/material.wgsl`).
// Names are prefixed so authored UI shaders can import this module without
// colliding with their own material uniforms, textures, or helpers.

const ACACIA_UI_ABI_REVISION: u32 = 1u;

struct AcaciaUiUniforms {
    // Element border-box bounds [x, y, width, height] in canvas coordinates.
    element_rect: vec4<f32>,
    // Active clip bounds [x, y, width, height] in canvas coordinates.
    clip_rect: vec4<f32>,
    // Layer pass surface bounds [x, y, width, height] in canvas coordinates.
    surface_rect: vec4<f32>,
    // Active UV region [u_min, v_min, u_max, v_max] in `acacia_ui_coverage_texture`.
    surface_uv: vec4<f32>,
    // (opacity, has_coverage, target_srgb_encode, has_clip).
    params: vec4<f32>,
};

struct AcaciaUiVertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) surface_uv: vec2<f32>,
    @location(2) canvas_position: vec2<f32>,
};

@group(0) @binding(0)
var<uniform> acacia_ui: AcaciaUiUniforms;

@group(0) @binding(1)
var acacia_ui_coverage_texture: texture_2d<f32>;

@group(0) @binding(2)
var acacia_ui_coverage_sampler: sampler;

fn acacia_ui_quad_corner(vertex_index: u32) -> vec2<f32> {
    switch (vertex_index % 6u) {
        case 0u: { return vec2<f32>(0.0, 0.0); }
        case 1u: { return vec2<f32>(1.0, 0.0); }
        case 2u: { return vec2<f32>(0.0, 1.0); }
        case 3u: { return vec2<f32>(0.0, 1.0); }
        case 4u: { return vec2<f32>(1.0, 0.0); }
        default: { return vec2<f32>(1.0, 1.0); }
    }
}

fn acacia_ui_vertex(vertex_index: u32) -> AcaciaUiVertexOutput {
    let corner = acacia_ui_quad_corner(vertex_index);
    let canvas_position = acacia_ui.surface_rect.xy + corner * acacia_ui.surface_rect.zw;
    let safe_size = max(acacia_ui.element_rect.zw, vec2<f32>(1e-5, 1e-5));
    var out: AcaciaUiVertexOutput;
    out.clip_position = vec4<f32>(corner.x * 2.0 - 1.0, 1.0 - corner.y * 2.0, 0.0, 1.0);
    out.uv = (canvas_position - acacia_ui.element_rect.xy) / safe_size;
    out.surface_uv = mix(acacia_ui.surface_uv.xy, acacia_ui.surface_uv.zw, corner);
    out.canvas_position = canvas_position;
    return out;
}

fn acacia_ui_element_rect() -> vec4<f32> {
    return acacia_ui.element_rect;
}

fn acacia_ui_clip_rect() -> vec4<f32> {
    return acacia_ui.clip_rect;
}

fn acacia_ui_opacity() -> f32 {
    return max(acacia_ui.params.x, 0.0);
}

fn acacia_ui_has_coverage() -> bool {
    return acacia_ui.params.y > 0.5;
}

fn acacia_ui_in_clip(canvas_position: vec2<f32>) -> bool {
    if (acacia_ui.params.w <= 0.5) {
        return true;
    }
    let clip_min = acacia_ui.clip_rect.xy;
    let clip_max = acacia_ui.clip_rect.xy + max(acacia_ui.clip_rect.zw, vec2<f32>(0.0));
    return canvas_position.x >= clip_min.x
        && canvas_position.x < clip_max.x
        && canvas_position.y >= clip_min.y
        && canvas_position.y < clip_max.y;
}

fn acacia_ui_linear_to_srgb(color: vec3<f32>) -> vec3<f32> {
    let clamped = max(color, vec3<f32>(0.0));
    let cutoff = vec3<f32>(0.0031308);
    let lo = clamped * 12.92;
    let hi = 1.055 * pow(clamped, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, clamped <= cutoff);
}

fn acacia_ui_srgb_to_linear(color: vec3<f32>) -> vec3<f32> {
    let clamped = max(color, vec3<f32>(0.0));
    let cutoff = vec3<f32>(0.04045);
    let lo = clamped / 12.92;
    let hi = pow((clamped + 0.055) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, clamped <= cutoff);
}

// Sample the element's rasterized coverage surface in linear premultiplied RGBA.
fn acacia_ui_coverage(input: AcaciaUiVertexOutput) -> vec4<f32> {
    let texel = textureSampleLevel(acacia_ui_coverage_texture, acacia_ui_coverage_sampler, input.surface_uv, 0.0);
    if (texel.a <= 0.0001) {
        return vec4<f32>(0.0);
    }
    if (acacia_ui.params.z > 0.5) {
        let straight_srgb = clamp(texel.rgb / texel.a, vec3<f32>(0.0), vec3<f32>(1.0));
        let straight_linear = acacia_ui_srgb_to_linear(straight_srgb);
        return vec4<f32>(straight_linear * texel.a, texel.a);
    }
    return texel;
}

fn acacia_ui_coverage_alpha(input: AcaciaUiVertexOutput) -> f32 {
    return textureSampleLevel(acacia_ui_coverage_texture, acacia_ui_coverage_sampler, input.surface_uv, 0.0).a;
}

// Convert straight linear RGBA into premultiplied target-encoded UI layer output
// with clip and opacity applied.
fn acacia_ui_output(input: AcaciaUiVertexOutput, color: vec4<f32>) -> vec4<f32> {
    if (!acacia_ui_in_clip(input.canvas_position)) {
        return vec4<f32>(0.0);
    }
    let alpha = clamp(color.a, 0.0, 1.0) * acacia_ui_opacity();
    var rgb = clamp(color.rgb, vec3<f32>(0.0), vec3<f32>(1.0));
    if (acacia_ui.params.z > 0.5) {
        rgb = acacia_ui_linear_to_srgb(rgb);
    }
    return vec4<f32>(rgb * alpha, alpha);
}

fn acacia_ui_masked_output(input: AcaciaUiVertexOutput, color: vec4<f32>) -> vec4<f32> {
    var mask = 1.0;
    if (acacia_ui_has_coverage()) {
        mask = acacia_ui_coverage_alpha(input);
    }
    return acacia_ui_output(input, vec4<f32>(color.rgb, color.a * mask));
}

fn acacia_ui_output_premultiplied(input: AcaciaUiVertexOutput, premultiplied: vec4<f32>) -> vec4<f32> {
    if (premultiplied.a <= 0.0001) {
        return vec4<f32>(0.0);
    }
    let straight = premultiplied.rgb / premultiplied.a;
    return acacia_ui_output(input, vec4<f32>(straight, premultiplied.a));
}
