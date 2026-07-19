//! Shared WGSL helper functions.
//!
//! Procedural/UV nodes that need a reusable function register its id; the
//! emitter then emits each referenced helper's body exactly once per module
//! (spec §5.5 / §13.2.3), before the fragment entry point so the functions are
//! declared before use.

/// Value/gradient noise approximating Perlin noise, range ~[-1, 1].
const PERLIN: &str = "fn _sg_hash12(p: vec2<f32>) -> f32 {\n\
    \x20   var p3 = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);\n\
    \x20   p3 = p3 + vec3<f32>(dot(p3, vec3<f32>(p3.y, p3.z, p3.x) + vec3<f32>(33.33)));\n\
    \x20   return fract((p3.x + p3.y) * p3.z);\n\
}\n\
fn perlin_noise(p: vec2<f32>) -> f32 {\n\
    \x20   let i = floor(p);\n\
    \x20   let f = fract(p);\n\
    \x20   let u = f * f * (vec2<f32>(3.0) - 2.0 * f);\n\
    \x20   let a = _sg_hash12(i + vec2<f32>(0.0, 0.0));\n\
    \x20   let b = _sg_hash12(i + vec2<f32>(1.0, 0.0));\n\
    \x20   let c = _sg_hash12(i + vec2<f32>(0.0, 1.0));\n\
    \x20   let d = _sg_hash12(i + vec2<f32>(1.0, 1.0));\n\
    \x20   return mix(mix(a, b, u.x), mix(c, d, u.x), u.y) * 2.0 - 1.0;\n\
}\n";

/// Rotate a UV coordinate around a center by `angle` radians.
const ROTATE_UV: &str =
    "fn sg_rotate_uv(uv: vec2<f32>, center: vec2<f32>, angle: f32) -> vec2<f32> {\n\
    \x20   let s = sin(angle);\n\
    \x20   let c = cos(angle);\n\
    \x20   let p = uv - center;\n\
    \x20   return vec2<f32>(p.x * c - p.y * s, p.x * s + p.y * c) + center;\n\
}\n";

/// Checkerboard parity pattern returning 0 or 1.
const CHECKER: &str = "fn sg_checker(uv: vec2<f32>, scale: f32) -> f32 {\n\
    \x20   let c = floor(uv * scale);\n\
    \x20   let s = c.x + c.y;\n\
    \x20   return s - 2.0 * floor(s * 0.5);\n\
}\n";

/// 2D simplex noise (Ashima/Gustavson), range ~[-1, 1].
const SIMPLEX: &str = r#"fn _sg_mod289_2(x: vec2<f32>) -> vec2<f32> { return x - floor(x * (1.0 / 289.0)) * 289.0; }
fn _sg_mod289_3(x: vec3<f32>) -> vec3<f32> { return x - floor(x * (1.0 / 289.0)) * 289.0; }
fn _sg_permute(x: vec3<f32>) -> vec3<f32> { return _sg_mod289_3(((x * 34.0) + vec3<f32>(1.0)) * x); }
fn simplex_noise(v: vec2<f32>) -> f32 {
    let c = vec4<f32>(0.211324865405187, 0.366025403784439, -0.577350269189626, 0.024390243902439);
    var i = floor(v + vec2<f32>(dot(v, c.yy)));
    let x0 = v - i + vec2<f32>(dot(i, c.xx));
    var i1 = vec2<f32>(0.0, 1.0);
    if (x0.x > x0.y) { i1 = vec2<f32>(1.0, 0.0); }
    let x12_a = x0 + c.xx - i1;
    let x12_b = x0 + c.zz;
    i = _sg_mod289_2(i);
    let p = _sg_permute(_sg_permute(i.y + vec3<f32>(0.0, i1.y, 1.0)) + i.x + vec3<f32>(0.0, i1.x, 1.0));
    var m = max(vec3<f32>(0.5) - vec3<f32>(dot(x0, x0), dot(x12_a, x12_a), dot(x12_b, x12_b)), vec3<f32>(0.0));
    m = m * m;
    m = m * m;
    let x = 2.0 * fract(p * c.www) - vec3<f32>(1.0);
    let h = abs(x) - vec3<f32>(0.5);
    let ox = floor(x + vec3<f32>(0.5));
    let a0 = x - ox;
    m = m * (vec3<f32>(1.79284291400159) - 0.85373472095314 * (a0 * a0 + h * h));
    let g = vec3<f32>(
        a0.x * x0.x + h.x * x0.y,
        a0.y * x12_a.x + h.y * x12_a.y,
        a0.z * x12_b.x + h.z * x12_b.y,
    );
    return 130.0 * dot(m, g);
}
"#;

/// 2D value noise, range ~[-1, 1].
const VALUE_NOISE: &str = r#"fn _sg_val_hash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(127.1, 311.7))) * 43758.5453);
}
fn value_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (vec2<f32>(3.0) - 2.0 * f);
    let a = _sg_val_hash(i);
    let b = _sg_val_hash(i + vec2<f32>(1.0, 0.0));
    let c = _sg_val_hash(i + vec2<f32>(0.0, 1.0));
    let d = _sg_val_hash(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y) * 2.0 - 1.0;
}
"#;

/// Voronoi/cellular noise: distance to the nearest cell point, range ~[0, 1.4].
const VORONOI: &str = r#"fn _sg_vor_hash(p: vec2<f32>) -> vec2<f32> {
    let q = vec2<f32>(dot(p, vec2<f32>(127.1, 311.7)), dot(p, vec2<f32>(269.5, 183.3)));
    return fract(sin(q) * 43758.5453);
}
fn voronoi_noise(p: vec2<f32>) -> f32 {
    let n = floor(p);
    let f = fract(p);
    var md = 8.0;
    for (var j = -1; j <= 1; j = j + 1) {
        for (var i = -1; i <= 1; i = i + 1) {
            let g = vec2<f32>(f32(i), f32(j));
            let o = _sg_vor_hash(n + g);
            let r = g + o - f;
            md = min(md, dot(r, r));
        }
    }
    return sqrt(md);
}
"#;

/// Signed-distance shapes (negative inside the shape).
const SD_CIRCLE: &str = r#"fn sg_sd_circle(uv: vec2<f32>, center: vec2<f32>, radius: f32) -> f32 {
    return length(uv - center) - radius;
}
"#;

const SD_RECT: &str = r#"fn sg_sd_rect(uv: vec2<f32>, center: vec2<f32>, half_size: vec2<f32>) -> f32 {
    let d = abs(uv - center) - half_size;
    return length(max(d, vec2<f32>(0.0))) + min(max(d.x, d.y), 0.0);
}
"#;

const SD_ROUNDED_RECT: &str = r#"fn sg_sd_rounded_rect(uv: vec2<f32>, center: vec2<f32>, half_size: vec2<f32>, radius: f32) -> f32 {
    let d = abs(uv - center) - half_size + vec2<f32>(radius);
    return length(max(d, vec2<f32>(0.0))) + min(max(d.x, d.y), 0.0) - radius;
}
"#;

const SD_POLYGON: &str = r#"fn sg_sd_polygon(uv: vec2<f32>, center: vec2<f32>, radius: f32, sides: f32) -> f32 {
    let p = uv - center;
    let n = max(sides, 3.0);
    let a = atan2(p.x, p.y) + 3.14159265359;
    let r = 6.28318530718 / n;
    let d = cos(floor(0.5 + a / r) * r - a) * length(p);
    return d - radius;
}
"#;

/// Cartesian UV (around 0.5) to polar `(radius, angle)`.
const POLAR: &str = r#"fn sg_polar(uv: vec2<f32>) -> vec2<f32> {
    let c = (uv - vec2<f32>(0.5)) * 2.0;
    return vec2<f32>(length(c), atan2(c.y, c.x));
}
"#;

/// Spherical/fish-eye UV distortion around the 0.5 center.
const SPHERIZE: &str = r#"fn sg_spherize(uv: vec2<f32>, strength: f32) -> vec2<f32> {
    let c = uv - vec2<f32>(0.5);
    let d = length(c);
    let z = sqrt(max(1.0 - d * d, 0.0));
    return uv - c * (1.0 - z) * strength;
}
"#;

/// Atlas flipbook: advance UV through a `cols * rows` grid by `frame`
/// (frame 0 = top-left).
const FLIPBOOK: &str = r#"fn sg_flipbook(uv: vec2<f32>, frame: f32, cols: f32, rows: f32) -> vec2<f32> {
    let total = max(cols * rows, 1.0);
    let f = floor(frame - total * floor(frame / total));
    let col = f - cols * floor(f / cols);
    let row = floor(f / cols);
    let cell = vec2<f32>(1.0 / cols, 1.0 / rows);
    let origin = vec2<f32>(col * cell.x, 1.0 - cell.y - row * cell.y);
    return origin + uv * cell;
}
"#;

/// HSV (each in [0,1]) to linear RGB and back (Inigo Quilez branchless form).
const HSV_TO_RGB: &str = r#"fn sg_hsv_to_rgb(c: vec3<f32>) -> vec3<f32> {
    let k = vec4<f32>(1.0, 2.0 / 3.0, 1.0 / 3.0, 3.0);
    let p = abs(fract(vec3<f32>(c.x) + k.xyz) * 6.0 - vec3<f32>(k.w));
    return c.z * mix(vec3<f32>(k.x), clamp(p - vec3<f32>(k.x), vec3<f32>(0.0), vec3<f32>(1.0)), c.y);
}
"#;

const RGB_TO_HSV: &str = r#"fn sg_rgb_to_hsv(c: vec3<f32>) -> vec3<f32> {
    let k = vec4<f32>(0.0, -1.0 / 3.0, 2.0 / 3.0, -1.0);
    let p = mix(vec4<f32>(c.b, c.g, k.w, k.z), vec4<f32>(c.g, c.b, k.x, k.y), step(c.b, c.g));
    let q = mix(vec4<f32>(p.x, p.y, p.w, c.r), vec4<f32>(c.r, p.y, p.z, p.x), step(p.x, c.r));
    let d = q.x - min(q.w, q.y);
    let e = 1.0e-10;
    return vec3<f32>(abs(q.z + (q.w - q.y) / (6.0 * d + e)), d / (q.x + e), q.x);
}
"#;

/// Linear <-> sRGB transfer (component-wise, exact piecewise curve).
const LINEAR_TO_SRGB: &str = r#"fn sg_linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let cutoff = step(c, vec3<f32>(0.0031308));
    let higher = vec3<f32>(1.055) * pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4)) - vec3<f32>(0.055);
    let lower = c * 12.92;
    return mix(higher, lower, cutoff);
}
"#;

const SRGB_TO_LINEAR: &str = r#"fn sg_srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    let cutoff = step(c, vec3<f32>(0.04045));
    let higher = pow((c + vec3<f32>(0.055)) / 1.055, vec3<f32>(2.4));
    let lower = c / 12.92;
    return mix(higher, lower, cutoff);
}
"#;

/// WGSL body for a built-in helper id, if known.
pub fn builtin_helper(id: &str) -> Option<&'static str> {
    match id {
        "perlin_noise" => Some(PERLIN),
        "sg_rotate_uv" => Some(ROTATE_UV),
        "sg_checker" => Some(CHECKER),
        "simplex_noise" => Some(SIMPLEX),
        "value_noise" => Some(VALUE_NOISE),
        "voronoi_noise" => Some(VORONOI),
        "sg_sd_circle" => Some(SD_CIRCLE),
        "sg_sd_rect" => Some(SD_RECT),
        "sg_sd_rounded_rect" => Some(SD_ROUNDED_RECT),
        "sg_sd_polygon" => Some(SD_POLYGON),
        "sg_polar" => Some(POLAR),
        "sg_spherize" => Some(SPHERIZE),
        "sg_flipbook" => Some(FLIPBOOK),
        "sg_hsv_to_rgb" => Some(HSV_TO_RGB),
        "sg_rgb_to_hsv" => Some(RGB_TO_HSV),
        "sg_linear_to_srgb" => Some(LINEAR_TO_SRGB),
        "sg_srgb_to_linear" => Some(SRGB_TO_LINEAR),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_helpers_resolve() {
        assert!(builtin_helper("perlin_noise").is_some());
        assert!(builtin_helper("sg_rotate_uv").is_some());
        assert!(builtin_helper("sg_checker").is_some());
        assert!(builtin_helper("nope").is_none());
    }
}
