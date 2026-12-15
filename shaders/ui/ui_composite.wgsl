// Ordered filter stages and the composite that places an isolated UI layer.
//
// A layer draws into a surface of its own, at its own origin, and this is what
// draws that surface onto whatever the layer sits in. The quad is positioned in
// the parent's own space -- the same space the layer's batches would have been
// drawn in had they not been isolated -- so a nested layer composites into its
// parent's surface exactly the way a top level one composites into the target.
//
// The surface is padded up to a block, so only the corner of it holds the
// layer: `uv` says which corner, and nothing else in the pipeline needs to know
// the surface is larger than the layer that drew into it.
//
// Colour is premultiplied. A layer's batches blend onto a transparent surface,
// which leaves premultiplied pixels behind, so the composite blends with OVER
// on colour that is already multiplied through by its own alpha -- and undoes
// the multiply before it applies a colour transform, because a transform with
// an offset in it is stated about the colour rather than about the coverage.
//
// A blend mode is the pipeline's blend state where one expresses it. Every
// other mode is computed here, against a copy of what lies behind the layer,
// and laid down with OVER.

#import "ui_common.wgsl"

struct UIComposite {
    // The parent's own view matrix: the layer lands where its batches would.
    view: mat4x4<f32>,
    // The layer's bounds in the parent's space: origin then size.
    dest: vec4<f32>,
    // The corner of the surface the layer drew into: min then max.
    uv: vec4<f32>,
    mask_uv: vec4<f32>,
    // The layer's colour transform, a row per channel: weights then offset.
    // A shadow pass reads its straight tint from the first row.
    color_r: vec4<f32>,
    color_g: vec4<f32>,
    color_b: vec4<f32>,
    // (alpha multiplier, mask mode, blend mode, unused).
    params: vec4<f32>,
    // Analytic gradient mask parameters when `mask_gradient_stops.y > 0u`.
    mask_gradient_line: vec4<f32>,
    mask_gradient_size: vec2<f32>,
    mask_gradient_kind: u32,
    mask_gradient_repeating: u32,
    // (stop_start, stop_count, color_space, unused).
    mask_gradient_stops: vec4<u32>,
    // Canvas-space quad bounds corresponding to `dest` (`mask_origin` lookup).
    mask_dest: vec4<f32>,
    // Projects canvas pixels back into element-local space.
    mask_inverse: mat4x4<f32>,
    // Local `mask-origin` and `mask-clip` rectangles.
    mask_origin: vec4<f32>,
    mask_clip: vec4<f32>,
    mask_tile_origin: vec2<f32>,
    mask_tile_size: vec2<f32>,
    mask_tile_spacing: vec2<f32>,
    mask_repeat_mode: vec2<u32>,
    // (use_placement, clip_enabled, 0, 0).
    mask_flags: vec4<u32>,
}

@group(0) @binding(0) var<uniform> composite: UIComposite;
@group(0) @binding(1) var layer_texture: texture_2d<f32>;
@group(0) @binding(2) var layer_sampler: sampler;
// The mask, when there is one, a shadow's blurred coverage, or the copy of the
// backdrop a blend reads. A pass that reads none of them binds its own surface
// here and never reads it, so one layout serves them all.
@group(0) @binding(3) var mask_texture: texture_2d<f32>;
@group(0) @binding(4) var<storage, read> gradient_stops: array<UIGradientStop>;

const MASK_ALPHA: f32 = 1.0;
const MASK_LUMINANCE: f32 = 2.0;
// Rec. 709, over the linear colour a surface is sampled in.
const LUMA: vec3<f32> = vec3<f32>(0.2126, 0.7152, 0.0722);

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    // Where in the layer's own bounds this pixel is, which is how a mask is
    // read: over the subtree, not over any one box of it.
    @location(1) mask_uv: vec2<f32>,
    @location(2) mask_canvas: vec2<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32) -> VertexOutput {
    let corner = quad_corner(vertex_index);
    let position = composite.dest.xy + corner * composite.dest.zw;
    var out: VertexOutput;
    out.clip_position = composite.view * vec4<f32>(position, 0.0, 1.0);
    out.uv = composite.uv.xy + corner * (composite.uv.zw - composite.uv.xy);
    out.mask_uv = composite.mask_uv.xy + corner * (composite.mask_uv.zw - composite.mask_uv.xy);
    out.mask_canvas = composite.mask_dest.xy + corner * composite.mask_dest.zw;
    return out;
}

@vertex
fn vs_capture(@builtin(vertex_index) vertex_index: u32) -> VertexOutput {
    let corner = quad_corner(vertex_index);
    let position = composite.dest.xy + corner * composite.dest.zw;
    let source = composite.view * vec4<f32>(position, 0.0, 1.0);
    var out: VertexOutput;
    out.clip_position = vec4<f32>(corner.x * 2.0 - 1.0, 1.0 - corner.y * 2.0, 0.0, 1.0);
    out.uv = vec2<f32>(source.x / source.w * 0.5 + 0.5, 0.5 - source.y / source.w * 0.5);
    out.mask_uv = corner;
    out.mask_canvas = position;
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

fn from_target_rgb(rgb: vec3<f32>) -> vec3<f32> {
#ifdef TARGET_NEEDS_SRGB_ENCODE
    return rgb;
#else
    return linear_to_srgb(rgb);
#endif
}

fn to_target_rgb(srgb: vec3<f32>) -> vec3<f32> {
#ifdef TARGET_NEEDS_SRGB_ENCODE
    return srgb;
#else
    return srgb_to_linear(srgb);
#endif
}

fn mask_tile_coordinate(
    coordinate: f32,
    origin: f32,
    size: f32,
    spacing: f32,
    repeat_mode: u32,
) -> f32 {
    if (size <= 0.0) {
        return -1.0;
    }
    if (repeat_mode == 0u) {
        if (coordinate < origin || coordinate >= origin + size) {
            return -1.0;
        }
        return (coordinate - origin) / size;
    }
    let stride = size + spacing;
    if (stride <= 0.0) {
        return -1.0;
    }
    let relative = coordinate - origin;
    let within_stride = relative - floor(relative / stride) * stride;
    if (within_stride >= size) {
        return -1.0;
    }
    return within_stride / size;
}

fn sample_mask(mask_uv_fallback: vec2<f32>, canvas_pos: vec2<f32>) -> vec4<f32> {
    var sample_uv = mask_uv_fallback;
    if (composite.mask_flags.x != 0u) {
        let projected = composite.mask_inverse * vec4<f32>(canvas_pos, 0.0, 1.0);
        if (projected.w <= 0.0) {
            return vec4<f32>(0.0);
        }
        let local_pos = projected.xy / projected.w;
        if (composite.mask_flags.y != 0u) {
            let clip_box = composite.mask_clip;
            if (local_pos.x < clip_box.x
                || local_pos.y < clip_box.y
                || local_pos.x >= clip_box.x + clip_box.z
                || local_pos.y >= clip_box.y + clip_box.w)
            {
                return vec4<f32>(0.0);
            }
        }
        let rel = local_pos - composite.mask_origin.xy;
        let u = mask_tile_coordinate(
            rel.x,
            composite.mask_tile_origin.x,
            composite.mask_tile_size.x,
            composite.mask_tile_spacing.x,
            composite.mask_repeat_mode.x,
        );
        let v = mask_tile_coordinate(
            rel.y,
            composite.mask_tile_origin.y,
            composite.mask_tile_size.y,
            composite.mask_tile_spacing.y,
            composite.mask_repeat_mode.y,
        );
        if (u < 0.0 || v < 0.0) {
            return vec4<f32>(0.0);
        }
        sample_uv = vec2<f32>(u, v);
    }
    if (composite.mask_gradient_stops.y > 0u) {
        let mask_pos = sample_uv * composite.mask_gradient_size;
        let along = gradient_position_along_line(
            mask_pos,
            composite.mask_gradient_line.xy,
            composite.mask_gradient_line.zw,
            composite.mask_gradient_kind,
        );
        return sample_gradient_stops(
            along,
            composite.mask_gradient_stops.x,
            composite.mask_gradient_stops.y,
            composite.mask_gradient_repeating,
            composite.mask_gradient_stops.z,
        );
    }
    return textureSampleLevel(mask_texture, layer_sampler, sample_uv, 0.0);
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let blend = u32(composite.params.z);
    if (any(in.uv < composite.uv.xy) || any(in.uv > composite.uv.zw)) {
        return place(blend, vec4<f32>(0.0));
    }
    let texel = textureSampleLevel(layer_texture, layer_sampler, in.uv, 0.0);
    var alpha = texel.a * composite.params.x;
    let mode = composite.params.y;
    if (mode >= MASK_ALPHA) {
        let mask = sample_mask(in.mask_uv, in.mask_canvas);
        if (mode >= MASK_LUMINANCE) {
            alpha = alpha * dot(mask.rgb, LUMA) * mask.a;
        } else {
            alpha = alpha * mask.a;
        }
    }
    // CSS filter color matrices and mix-blend-modes operate on straight sRGB.
    let straight_target = clamp(texel.rgb / max(texel.a, 0.0001), vec3<f32>(0.0), vec3<f32>(1.0));
    let straight = from_target_rgb(straight_target);
    let transformed = vec3<f32>(
        dot(composite.color_r.rgb, straight) + composite.color_r.a,
        dot(composite.color_g.rgb, straight) + composite.color_g.a,
        dot(composite.color_b.rgb, straight) + composite.color_b.a,
    );
    var color = clamp(transformed, vec3<f32>(0.0), vec3<f32>(1.0));
    if (reads_backdrop(blend)) {
        let below = textureSampleLevel(mask_texture, layer_sampler, in.uv, 0.0);
        let backdrop_target = clamp(below.rgb / max(below.a, 0.0001), vec3<f32>(0.0), vec3<f32>(1.0));
        let backdrop = from_target_rgb(backdrop_target);
        color = mix(color, blended(blend, backdrop, color), below.a);
    }
    let out_rgb = to_target_rgb(color);
    return place(blend, vec4<f32>(out_rgb * alpha, alpha));
}

// Emptying a surface before the layer draws into it.
//
// A graph surface arrives either cleared to the graph's clear colour or holding
// whatever the pool left in it, and neither is the transparent black a layer
// has to start from. This writes that transparent black over the whole surface
// with blending off, which is the one thing a clear would have done.
@vertex
fn vs_clear(@builtin(vertex_index) vertex_index: u32) -> @builtin(position) vec4<f32> {
    let corner = quad_corner(vertex_index);
    return vec4<f32>(corner * 2.0 - vec2<f32>(1.0, 1.0), 0.0, 1.0);
}

@fragment
fn fs_clear() -> @location(0) vec4<f32> {
    return vec4<f32>(0.0, 0.0, 0.0, 0.0);
}

// Blend modes, numbered as `UIBlendMode::shader_code` numbers them. The ones a
// blend state computes are here only to be told apart from the rest.
const BLEND_NORMAL: u32 = 0u;
const BLEND_MULTIPLY: u32 = 1u;
const BLEND_SCREEN: u32 = 2u;
const BLEND_OVERLAY: u32 = 3u;
const BLEND_DARKEN: u32 = 4u;
const BLEND_LIGHTEN: u32 = 5u;
const BLEND_COLOR_DODGE: u32 = 6u;
const BLEND_COLOR_BURN: u32 = 7u;
const BLEND_HARD_LIGHT: u32 = 8u;
const BLEND_SOFT_LIGHT: u32 = 9u;
const BLEND_DIFFERENCE: u32 = 10u;
const BLEND_EXCLUSION: u32 = 11u;
const BLEND_HUE: u32 = 12u;
const BLEND_SATURATION: u32 = 13u;
const BLEND_COLOR: u32 = 14u;
const BLEND_LUMINOSITY: u32 = 15u;
const BLEND_PLUS_LIGHTER: u32 = 16u;
// The weights the compositing specification states its luminosity in.
const BLEND_LUMA: vec3<f32> = vec3<f32>(0.3, 0.59, 0.11);

fn reads_backdrop(blend: u32) -> bool {
    switch blend {
        case BLEND_NORMAL, BLEND_MULTIPLY, BLEND_SCREEN, BLEND_DARKEN, BLEND_LIGHTEN,
            BLEND_PLUS_LIGHTER: {
            return false;
        }
        default: {
            return true;
        }
    }
}

// What a composite writes for premultiplied `color`, given the blend state its
// pipeline was built with. Darken's is a minimum, which a transparent layer
// would win everywhere, so the layer is laid over white first: where it is
// absent the minimum is the backdrop, where it is opaque it is the layer.
fn place(blend: u32, color: vec4<f32>) -> vec4<f32> {
    if (blend == BLEND_DARKEN) {
        return vec4<f32>(color.rgb + vec3<f32>(1.0 - color.a), color.a);
    }
    return color;
}

// B(Cb, Cs) for every mode the shader blends, over straight colour in 0..1.
fn blended(blend: u32, backdrop: vec3<f32>, source: vec3<f32>) -> vec3<f32> {
    switch blend {
        case BLEND_OVERLAY: {
            return hard_light(source, backdrop);
        }
        case BLEND_COLOR_DODGE: {
            let dodge = min(vec3<f32>(1.0), backdrop / max(vec3<f32>(1.0) - source, vec3<f32>(0.0001)));
            let full = select(dodge, vec3<f32>(1.0), source >= vec3<f32>(1.0));
            return select(full, vec3<f32>(0.0), backdrop <= vec3<f32>(0.0));
        }
        case BLEND_COLOR_BURN: {
            let burn = vec3<f32>(1.0)
                - min(vec3<f32>(1.0), (vec3<f32>(1.0) - backdrop) / max(source, vec3<f32>(0.0001)));
            let none = select(burn, vec3<f32>(0.0), source <= vec3<f32>(0.0));
            return select(none, vec3<f32>(1.0), backdrop >= vec3<f32>(1.0));
        }
        case BLEND_HARD_LIGHT: {
            return hard_light(backdrop, source);
        }
        case BLEND_SOFT_LIGHT: {
            let near = ((16.0 * backdrop - 12.0) * backdrop + 4.0) * backdrop;
            let far = select(sqrt(backdrop), near, backdrop <= vec3<f32>(0.25));
            let darker = backdrop - (1.0 - 2.0 * source) * backdrop * (1.0 - backdrop);
            let lighter = backdrop + (2.0 * source - 1.0) * (far - backdrop);
            return select(lighter, darker, source <= vec3<f32>(0.5));
        }
        case BLEND_DIFFERENCE: {
            return abs(backdrop - source);
        }
        case BLEND_EXCLUSION: {
            return backdrop + source - 2.0 * backdrop * source;
        }
        case BLEND_HUE: {
            return set_lum(set_sat(source, sat(backdrop)), lum(backdrop));
        }
        case BLEND_SATURATION: {
            return set_lum(set_sat(backdrop, sat(source)), lum(backdrop));
        }
        case BLEND_COLOR: {
            return set_lum(source, lum(backdrop));
        }
        case BLEND_LUMINOSITY: {
            return set_lum(backdrop, lum(source));
        }
        default: {
            return source;
        }
    }
}

// Multiply where the top is dark, screen where it is light: `top` is what
// decides, which is the source for hard-light and the backdrop for overlay.
fn hard_light(bottom: vec3<f32>, top: vec3<f32>) -> vec3<f32> {
    let multiply = bottom * 2.0 * top;
    let lift = 2.0 * top - 1.0;
    let screen = bottom + lift - bottom * lift;
    return select(screen, multiply, top <= vec3<f32>(0.5));
}

fn lum(color: vec3<f32>) -> f32 {
    return dot(color, BLEND_LUMA);
}

fn sat(color: vec3<f32>) -> f32 {
    return max(color.r, max(color.g, color.b)) - min(color.r, min(color.g, color.b));
}

// Move `color` to luminosity `l`, then pull it back into gamut along the line
// to grey that keeps that luminosity.
fn set_lum(color: vec3<f32>, l: f32) -> vec3<f32> {
    let moved = color + vec3<f32>(l - lum(color));
    let at = lum(moved);
    let low = min(moved.r, min(moved.g, moved.b));
    let high = max(moved.r, max(moved.g, moved.b));
    var out = moved;
    if (low < 0.0) {
        out = vec3<f32>(at) + (out - vec3<f32>(at)) * at / (at - low);
    }
    if (high > 1.0) {
        out = vec3<f32>(at) + (out - vec3<f32>(at)) * (1.0 - at) / (high - at);
    }
    return out;
}

// Stretch `color` so its channels span `s`, the lowest at zero, keeping the
// order of its channels; a grey has no hue to stretch and goes to black.
fn set_sat(color: vec3<f32>, s: f32) -> vec3<f32> {
    let low = min(color.r, min(color.g, color.b));
    let high = max(color.r, max(color.g, color.b));
    if (high <= low) {
        return vec3<f32>(0.0);
    }
    return (color - vec3<f32>(low)) * s / (high - low);
}
