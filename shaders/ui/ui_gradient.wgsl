// ui/ui_gradient.wgsl - authored linear, radial and conic gradients for UI backgrounds
//
// A gradient is one rounded-rect quad sampling a one-dimensional ramp. Both
// halves of that arrive ready: the ramp is a row of a texture the UI rasterized
// from the authored stops, and the colour line is resolved against this quad on
// the CPU. What is left here is a position along the line and a texture read,
// which is why one pipeline draws every geometry -- they differ only in how
// `origin` and `extent` are read.

struct UiGradientInstance {
    position: vec2<f32>,
    size: vec2<f32>,
    corner_radii: vec4<f32>,
    color: vec4<f32>,
    origin: vec2<f32>,
    extent: vec2<f32>,
    kind: u32,
    ramp_row: u32,
    padding: vec2<u32>,
}

@group(0) @binding(0) var<uniform> view: mat4x4<f32>;
@group(0) @binding(1) var<storage, read> instances: array<UiGradientInstance>;
@group(1) @binding(0) var ramp_texture: texture_2d<f32>;
@group(1) @binding(1) var ramp_sampler: sampler;

const KIND_LINEAR: u32 = 0u;
const KIND_CONIC: u32 = 2u;
const TAU: f32 = 6.28318530717958647692;

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let cutoff = vec3<f32>(0.0031308);
    let srgb_lo = c * 12.92;
    let srgb_hi = 1.055 * pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(srgb_hi, srgb_lo, c <= cutoff);
}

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

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) local_position: vec2<f32>,
    @location(1) @interpolate(flat) instance_id: u32,
}

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> VertexOutput {
    let instance_id = idx / 6u;
    let vertex_id = idx % 6u;
    let inst = instances[instance_id];

    var corner: vec2<f32>;
    switch vertex_id {
        case 0u: { corner = vec2<f32>(0.0, 0.0); }
        case 1u: { corner = vec2<f32>(1.0, 0.0); }
        case 2u: { corner = vec2<f32>(0.0, 1.0); }
        case 3u: { corner = vec2<f32>(1.0, 0.0); }
        case 4u: { corner = vec2<f32>(1.0, 1.0); }
        default: { corner = vec2<f32>(0.0, 1.0); }
    }

    let world_pos = inst.position + corner * inst.size;
    var out: VertexOutput;
    out.clip_position = view * vec4<f32>(world_pos, 0.0, 1.0);
    out.local_position = corner * inst.size;
    out.instance_id = instance_id;
    return out;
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
// at local point `p` (0..size); negative inside. The same function the rect
// shader uses, so a gradient background and a flat one end on the same contour.
fn sdf_rounded_rect(p: vec2<f32>, size: vec2<f32>, radii: vec4<f32>) -> f32 {
    let half = max(size * 0.5, vec2<f32>(0.0));
    let centered = p - half;
    var r = radius_for_point(centered, radii);
    r = clamp(r, 0.0, min(half.x, half.y));
    let q = abs(centered) - half + vec2<f32>(r);
    return min(max(q.x, q.y), 0.0) + length(max(q, vec2<f32>(0.0))) - r;
}

// How far along the colour line a point lies, in `0..1` before clamping.
//
// A linear gradient projects onto its vector; a radial one measures the
// distance from its centre in units of its two radii, which is what makes an
// ellipse's iso-lines ellipses rather than circles; a conic one measures the
// angle clockwise from its start direction, as a share of a turn. A degenerate
// line -- a zero angle across a zero-width box, or a radius of zero -- has no
// interior to interpolate across, so everything reads as the far end.
fn position_along_line(p: vec2<f32>, origin: vec2<f32>, extent: vec2<f32>, kind: u32) -> f32 {
    let relative = p - origin;
    if kind == KIND_CONIC {
        // Pixels count downwards, so the cross product of the start direction
        // and the point is positive clockwise of it, as CSS turns.
        let across = extent.x * relative.y - extent.y * relative.x;
        let along = dot(extent, relative);
        return fract(atan2(across, along) / TAU);
    }
    if kind == KIND_LINEAR {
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

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let inst = instances[in.instance_id];
    let d = sdf_rounded_rect(in.local_position, inst.size, inst.corner_radii);
    let px = max(fwidth(d), 0.0001);
    let coverage = clamp(0.5 - d / px, 0.0, 1.0);

    let along = clamp(
        position_along_line(in.local_position, inst.origin, inst.extent, inst.kind),
        0.0,
        1.0,
    );
    // Sample at the centre of the row this gradient was rasterized into, and
    // half a texel in from each end of it, so the ramp's own end texels are
    // read whole rather than blended with the clamped edge.
    let dimensions = vec2<f32>(textureDimensions(ramp_texture));
    let u = (0.5 + along * (dimensions.x - 1.0)) / dimensions.x;
    let v = (f32(inst.ramp_row) + 0.5) / dimensions.y;
    let ramp = textureSampleLevel(ramp_texture, ramp_sampler, vec2<f32>(u, v), 0.0);

    let color = ramp * inst.color;
    return encode_target(vec4<f32>(color.rgb, color.a * coverage));
}
