// ui/ui_common.wgsl - Shared UI quad geometry, rounded-rect SDF, and target encode helpers
#import "../common/color.wgsl"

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

// Unit quad corner expansion as two triangles over six vertices.
fn quad_corner(vertex_index: u32) -> vec2<f32> {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 1.0),
    );
    return corners[vertex_index % 6u];
}

// Pick the corner radius for the quadrant a centred point falls in.
// radii = [top_left, top_right, bottom_right, bottom_left]; +x right, +y down.
fn radius_for_point(centered: vec2<f32>, radii: vec4<f32>) -> f32 {
    let top = centered.y < 0.0;
    let left_col = select(radii.w, radii.x, top);
    let right_col = select(radii.z, radii.y, top);
    return select(right_col, left_col, centered.x < 0.0);
}

// Signed distance to a rounded rect of `size` with per-corner radii, evaluated
// at local point `p` (0..size); negative inside.
//
// The `min(max(q.x, q.y), 0.0)` term carries the interior distance for border
// patterns and blurred shadows; `rounded_rect_px` derives the screen-space
// filter width from the smooth Jacobian of `p` rather than `fwidth` across the
// 45-degree corner medial ridge.
fn sdf_rounded_rect(p: vec2<f32>, size: vec2<f32>, radii: vec4<f32>) -> f32 {
    let half = max(size * 0.5, vec2<f32>(0.0));
    let centered = p - half;
    var r = radius_for_point(centered, radii);
    r = clamp(r, 0.0, min(half.x, half.y));
    let q = abs(centered) - half + vec2<f32>(r);
    return min(max(q.x, q.y), 0.0) + length(max(q, vec2<f32>(0.0))) - r;
}

// Euclidean screen-space filter width of `sdf_rounded_rect(p, size, radii)`
// from the smooth Jacobian `(p_dx, p_dy)` and the SDF's analytic local unit
// gradient, avoiding 2x2 quad finite differences across `q.x == q.y`.
fn rounded_rect_px(
    p: vec2<f32>,
    size: vec2<f32>,
    radii: vec4<f32>,
    p_dx: vec2<f32>,
    p_dy: vec2<f32>,
) -> f32 {
    let half = max(size * 0.5, vec2<f32>(0.0));
    let centered = p - half;
    var r = radius_for_point(centered, radii);
    r = clamp(r, 0.0, min(half.x, half.y));
    let q = abs(centered) - half + vec2<f32>(r);
    let sign_xy = select(vec2<f32>(-1.0), vec2<f32>(1.0), centered >= vec2<f32>(0.0));
    var local_grad = select(vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), q.x > q.y);
    if q.x > 0.0 && q.y > 0.0 {
        local_grad = normalize(q / max(q.x, q.y));
    }
    let grad = sign_xy * local_grad;
    return max(length(vec2<f32>(dot(grad, p_dx), dot(grad, p_dy))), 0.0001);
}

// Signed distance to a rounded rect with independent horizontal (`rx`) and
// vertical (`ry`) elliptical corner radii, evaluated at local point `p`.
fn sdf_elliptical_rounded_rect(
    p: vec2<f32>,
    size: vec2<f32>,
    rx: vec4<f32>,
    ry: vec4<f32>,
) -> f32 {
    let half = max(size * 0.5, vec2<f32>(0.0));
    let centered = p - half;
    let b = abs(centered) - half;
    let d_box = min(max(b.x, b.y), 0.0) + length(max(b, vec2<f32>(0.0)));
    let r = clamp(
        vec2<f32>(radius_for_point(centered, rx), radius_for_point(centered, ry)),
        vec2<f32>(0.0),
        half,
    );
    let q = abs(centered) - (half - r);
    if r.x <= 0.0 || r.y <= 0.0 || q.x <= 0.0 || q.y <= 0.0 {
        return d_box;
    }
    let k0 = length(q / r);
    let k1 = length(q / (r * r));
    let d_ellipse = select(-min(r.x, r.y), k0 * (k0 - 1.0) / k1, k1 > 1e-6);
    return max(d_box, d_ellipse);
}

// Euclidean screen-space filter width of `sdf_elliptical_rounded_rect`.
// Matches `rounded_rect_px` whenever `rx == ry <= min(half.x, half.y)`.
fn elliptical_rounded_rect_px(
    p: vec2<f32>,
    size: vec2<f32>,
    rx: vec4<f32>,
    ry: vec4<f32>,
    p_dx: vec2<f32>,
    p_dy: vec2<f32>,
) -> f32 {
    let half = max(size * 0.5, vec2<f32>(0.0));
    let centered = p - half;
    let b = abs(centered) - half;
    let r = clamp(
        vec2<f32>(radius_for_point(centered, rx), radius_for_point(centered, ry)),
        vec2<f32>(0.0),
        half,
    );
    let q = abs(centered) - (half - r);
    let sign_xy = select(vec2<f32>(-1.0), vec2<f32>(1.0), centered >= vec2<f32>(0.0));
    var local_grad = select(vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), b.x > b.y);
    if b.x > 0.0 && b.y > 0.0 {
        local_grad = normalize(b / max(b.x, b.y));
    }
    if r.x > 0.0 && r.y > 0.0 && q.x > 0.0 && q.y > 0.0 {
        let g = q / (r * r);
        let g_max = max(g.x, g.y);
        if g_max > 0.0 {
            local_grad = normalize(g / g_max);
        }
    }
    let grad = sign_xy * local_grad;
    return max(length(vec2<f32>(dot(grad, p_dx), dot(grad, p_dy))), 0.0001);
}

struct UIGradientStop {
    color: vec4<f32>,
    offset: f32,
    _pad0: f32,
    _pad1: f32,
    _pad2: f32,
}

const GRADIENT_KIND_LINEAR: u32 = 0u;
const GRADIENT_KIND_RADIAL: u32 = 1u;
const GRADIENT_KIND_CONIC: u32 = 2u;

const GRADIENT_SPACE_SRGB: u32 = 0u;
const GRADIENT_SPACE_SRGB_LINEAR: u32 = 1u;
const GRADIENT_SPACE_OKLAB: u32 = 2u;
const GRADIENT_SPACE_OKLCH: u32 = 3u;

const GRADIENT_PI: f32 = 3.14159265358979323846;
const GRADIENT_TAU: f32 = 6.28318530717958647692;

fn gradient_position_along_line(p: vec2<f32>, origin: vec2<f32>, extent: vec2<f32>, kind: u32) -> f32 {
    let relative = p - origin;
    if kind == GRADIENT_KIND_CONIC {
        let across = extent.x * relative.y - extent.y * relative.x;
        let along = dot(extent, relative);
        let safe_along = select(along, 1.0, abs(across) < 1e-6 && abs(along) < 1e-6);
        return fract(atan2(across, safe_along) / GRADIENT_TAU);
    }
    if kind == GRADIENT_KIND_LINEAR {
        let denominator = dot(extent, extent);
        if denominator <= 0.0 {
            return 1.0;
        }
        return dot(relative, extent) / denominator;
    }
    if extent.x <= 0.0 || extent.y <= 0.0 {
        return 1.0;
    }
    return length(relative / extent);
}

fn cbrt_signed(x: f32) -> f32 {
    return select(0.0, sign(x) * pow(max(abs(x), 1e-7), 1.0 / 3.0), abs(x) >= 1e-7);
}

fn linear_srgb_to_oklab(c: vec3<f32>) -> vec3<f32> {
    let l = 0.4122214708 * c.r + 0.5363325363 * c.g + 0.0514459929 * c.b;
    let m = 0.2119034982 * c.r + 0.6806995451 * c.g + 0.1073969566 * c.b;
    let s = 0.0883024619 * c.r + 0.2817188376 * c.g + 0.6299787005 * c.b;
    let l_ = cbrt_signed(l);
    let m_ = cbrt_signed(m);
    let s_ = cbrt_signed(s);
    return vec3<f32>(
        0.2104542553 * l_ + 0.7936177850 * m_ - 0.0040720468 * s_,
        1.9779984951 * l_ - 2.4285922050 * m_ + 0.4505937099 * s_,
        0.0259040371 * l_ + 0.7827717662 * m_ - 0.8086757660 * s_,
    );
}

fn oklab_to_linear_srgb(lab: vec3<f32>) -> vec3<f32> {
    let l_ = lab.x + 0.3963377774 * lab.y + 0.2158037573 * lab.z;
    let m_ = lab.x - 0.1055613458 * lab.y - 0.0638541728 * lab.z;
    let s_ = lab.x - 0.0894841775 * lab.y - 1.2914855480 * lab.z;
    let l = l_ * l_ * l_;
    let m = m_ * m_ * m_;
    let s = s_ * s_ * s_;
    return vec3<f32>(
         4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
        -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
        -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s,
    );
}

fn gradient_interpolate_linear(c0: vec4<f32>, c1: vec4<f32>, u: f32, color_space: u32) -> vec4<f32> {
    let alpha = mix(c0.a, c1.a, u);
    if color_space == GRADIENT_SPACE_SRGB_LINEAR {
        let l0 = srgb_to_linear(c0.rgb);
        let l1 = srgb_to_linear(c1.rgb);
        let premul = mix(l0 * c0.a, l1 * c1.a, u);
        let rgb = select(vec3<f32>(0.0), premul / alpha, alpha > 1e-5);
        return vec4<f32>(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)), alpha);
    }
    if color_space == GRADIENT_SPACE_OKLAB {
        let lab0 = linear_srgb_to_oklab(srgb_to_linear(c0.rgb));
        let lab1 = linear_srgb_to_oklab(srgb_to_linear(c1.rgb));
        let premul = mix(lab0 * c0.a, lab1 * c1.a, u);
        let lab = select(vec3<f32>(0.0), premul / alpha, alpha > 1e-5);
        let rgb = oklab_to_linear_srgb(lab);
        return vec4<f32>(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)), alpha);
    }
    if color_space == GRADIENT_SPACE_OKLCH {
        let lab0 = linear_srgb_to_oklab(srgb_to_linear(c0.rgb));
        let lab1 = linear_srgb_to_oklab(srgb_to_linear(c1.rgb));
        let ch0 = length(lab0.yz);
        let ch1 = length(lab1.yz);
        let achr0 = ch0 < 1e-4;
        let achr1 = ch1 < 1e-4;
        var h0 = atan2(lab0.z, select(lab0.y, 1.0, achr0));
        var h1 = atan2(lab1.z, select(lab1.y, 1.0, achr1));
        if achr0 && !achr1 {
            h0 = h1;
        } else if achr1 && !achr0 {
            h1 = h0;
        }
        var dh = h1 - h0;
        if dh > GRADIENT_PI {
            dh = dh - GRADIENT_TAU;
        } else if dh < -GRADIENT_PI {
            dh = dh + GRADIENT_TAU;
        }
        let h = select(h0 + dh * u, 0.0, achr0 && achr1);
        let l = select(0.0, mix(lab0.x * c0.a, lab1.x * c1.a, u) / alpha, alpha > 1e-5);
        let ch = select(0.0, mix(ch0 * c0.a, ch1 * c1.a, u) / alpha, alpha > 1e-5);
        let rgb = oklab_to_linear_srgb(vec3<f32>(l, ch * cos(h), ch * sin(h)));
        return vec4<f32>(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)), alpha);
    }
    let premul = mix(c0.rgb * c0.a, c1.rgb * c1.a, u);
    let srgb = select(vec3<f32>(0.0), premul / alpha, alpha > 1e-5);
    return vec4<f32>(srgb_to_linear(clamp(srgb, vec3<f32>(0.0), vec3<f32>(1.0))), alpha);
}
