// post/temporal_aa.wgsl - Resolves the scene colour over frames.
//
// Each frame of a view draws its scene through a projection offset by a
// sub-pixel jitter. fs_main rebuilds the colour at each pixel's centre
// from the jittered 3x3 around it, finds where that surface was in the
// previous frame from the motion of the closest surface in the 3x3, reads
// the view's resolved history there, holds it to the colours the 3x3 spans
// and blends a fraction of this frame into it. A pixel marked reactive,
// drawn without the jitter and without motion, takes that share of itself
// from this frame's own texel instead, and stays out of the colour and the
// range its neighbours resolve from. Colours are scene-referred
// and carry the frame's pre-exposure; the history is rescaled by the ratio
// of this frame's pre-exposure to the previous frame's.
#import "../common/motion.wgsl"

struct FullscreenOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32) -> FullscreenOutput {
    var out: FullscreenOutput;
    let x = f32(i32(vertex_index & 1u) * 4 - 1);
    let y = f32(i32(vertex_index & 2u) * 2 - 1);
    out.position = vec4<f32>(x, y, 0.0, 1.0);
    out.uv = vec2<f32>((x + 1.0) * 0.5, (1.0 - y) * 0.5);
    return out;
}

struct TemporalAaParams {
    // This frame's jittered inverse view-projection, its unjittered
    // view-projection and the previous frame's: the camera's motion.
    inv_view_proj: mat4x4<f32>,
    unjittered_view_proj: mat4x4<f32>,
    prev_view_proj: mat4x4<f32>,
    camera_position: vec3<f32>,
    // 1 for a perspective view, whose far plane is the sky.
    perspective: u32,
    // This frame's jitter, in clip space, x right and y up.
    jitter: vec2<f32>,
    // One over the size of the scene colour, in texels.
    texel_size: vec2<f32>,
    // The share of this frame in the blend, before anti-flicker.
    current_frame_weight: f32,
    sharpness: f32,
    anti_flicker: f32,
    // This frame's pre-exposure over the previous frame's.
    exposure_ratio: f32,
    // 0 low, 1 medium, 2 high.
    quality: u32,
    // 1 when the history holds the view's previous frame.
    history_valid: u32,
    // 1 when the motion texture holds the objects that moved.
    has_motion: u32,
    // 1 when the reactive texture holds the pixels to take from this
    // frame.
    has_reactive: u32,
    output_texel_size: vec2<f32>,
    upscale: u32,
    _padding: u32,
};

@group(0) @binding(0) var scene_tex: texture_2d<f32>;
@group(0) @binding(1) var history_tex: texture_2d<f32>;
@group(0) @binding(2) var depth_tex: texture_depth_2d;
@group(0) @binding(3) var motion_tex: texture_2d<f32>;
@group(0) @binding(4) var linear_clamp: sampler;
@group(0) @binding(5) var<uniform> params: TemporalAaParams;
@group(0) @binding(6) var reactive_tex: texture_2d<f32>;

const QUALITY_LOW: u32 = 0u;
const QUALITY_HIGH: u32 = 2u;
// The Gaussian the 3x3 is weighed with: exp(-2.29 d^2) for a sample d
// pixels from the pixel centre, close to a Blackman-Harris of width 3.3.
const RECONSTRUCTION_FALLOFF: f32 = 2.29;
// How many standard deviations around the 3x3's mean the high quality clip
// spans.
const VARIANCE_GAMMA: f32 = 1.0;

fn luminance(color: vec3<f32>) -> f32 {
    return dot(color, vec3<f32>(0.2126, 0.7152, 0.0722));
}

fn rgb_to_ycocg(c: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(
        0.25 * c.r + 0.5 * c.g + 0.25 * c.b,
        0.5 * c.r - 0.5 * c.b,
        -0.25 * c.r + 0.5 * c.g - 0.25 * c.b,
    );
}

fn ycocg_to_rgb(c: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(c.x + c.y - c.z, c.x + c.z, c.x - c.y - c.z);
}

fn history_tap(uv: vec2<f32>) -> vec3<f32> {
    return textureSampleLevel(history_tex, linear_clamp, uv, 0.0).rgb;
}

// The history at `uv`, bicubic (Catmull-Rom) in five bilinear taps: the
// 4x4 kernel without its corners.
fn sample_history_catmull_rom(uv: vec2<f32>) -> vec3<f32> {
    let size = vec2<f32>(textureDimensions(history_tex));
    let position = uv * size;
    let center = floor(position - 0.5) + 0.5;
    let f = position - center;
    let f2 = f * f;
    let f3 = f2 * f;
    let w0 = f2 - 0.5 * (f3 + f);
    let w1 = 1.5 * f3 - 2.5 * f2 + 1.0;
    let w3 = 0.5 * (f3 - f2);
    let w2 = 1.0 - w0 - w1 - w3;
    let w12 = w1 + w2;
    let tc0 = (center - 1.0) / size;
    let tc12 = (center + w2 / w12) / size;
    let tc3 = (center + 2.0) / size;
    let a = w12.x * w0.y;
    let b = w0.x * w12.y;
    let c = w12.x * w12.y;
    let d = w3.x * w12.y;
    let e = w12.x * w3.y;
    let sum = history_tap(vec2<f32>(tc12.x, tc0.y)) * a
        + history_tap(vec2<f32>(tc0.x, tc12.y)) * b
        + history_tap(tc12) * c
        + history_tap(vec2<f32>(tc3.x, tc12.y)) * d
        + history_tap(vec2<f32>(tc12.x, tc3.y)) * e;
    let total = a + b + c + d + e;
    return max(sum / total, vec3<f32>(0.0));
}

// `p` moved toward the centre of the box from `lo` to `hi` until it lies in
// it.
fn clip_to_box(lo: vec3<f32>, hi: vec3<f32>, p: vec3<f32>) -> vec3<f32> {
    let center = 0.5 * (hi + lo);
    let extent = 0.5 * (hi - lo) + vec3<f32>(1e-6);
    let offset = p - center;
    let units = abs(offset / extent);
    let furthest = max(units.x, max(units.y, units.z));
    if furthest > 1.0 {
        return center + offset / furthest;
    }
    return p;
}

@fragment
fn fs_main(in: FullscreenOutput) -> @location(0) vec4<f32> {
    let size = vec2<i32>(textureDimensions(scene_tex));
    let uv = in.position.xy * params.output_texel_size;
    let render_position = uv / params.texel_size - 0.5;
    let pixel = clamp(vec2<i32>(floor(render_position + 0.5)), vec2<i32>(0), size - 1);
    // How far this frame's jitter moves the image, in pixels, x right and
    // y down: each texel shows the scene that far from its centre the
    // other way.
    let jitter_pixels = vec2<f32>(params.jitter.x, -params.jitter.y) * 0.5 / params.texel_size;
    let high = params.quality == QUALITY_HIGH;

    let center = textureSampleLevel(scene_tex, linear_clamp, uv, 0.0);
    var sum = vec3<f32>(0.0);
    var weight_sum = 0.0;
    var nearest_weight = 0.0;
    var mean = vec3<f32>(0.0);
    var box_min = vec3<f32>(3.0e38);
    var box_max = vec3<f32>(-3.0e38);
    var moment1 = vec3<f32>(0.0);
    var moment2 = vec3<f32>(0.0);
    var count = 0.0;
    var closest = pixel;
    var closest_depth = textureLoad(depth_tex, pixel, 0);
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let texel = clamp(pixel + vec2<i32>(x, y), vec2<i32>(0), size - 1);
            let color = max(textureLoad(scene_tex, texel, 0).rgb, vec3<f32>(0.0));
            // The share of a neighbour the jittered scene covers: what a
            // reactive texel shows was drawn over it at its own centre, and
            // is no sample of the scene around this pixel.
            var scene = 1.0;
            if params.has_reactive != 0u && (x != 0 || y != 0) {
                scene = 1.0 - saturate(textureLoad(reactive_tex, texel, 0).r);
            }
            let offset = (vec2<f32>(texel) - render_position - jitter_pixels)
                * params.texel_size / params.output_texel_size;
            let weight = exp(-RECONSTRUCTION_FALLOFF * dot(offset, offset)) * scene;
            sum += color * weight;
            weight_sum += weight;
            nearest_weight = max(nearest_weight, weight);
            let space = select(color, rgb_to_ycocg(color), high);
            mean += color * scene;
            moment1 += space * scene;
            moment2 += space * space * scene;
            count += scene;
            if scene >= 0.5 {
                box_min = min(box_min, space);
                box_max = max(box_max, space);
            }
            let depth = textureLoad(depth_tex, texel, 0);
            if depth < closest_depth {
                closest_depth = depth;
                closest = texel;
            }
        }
    }
    var current = sum / max(weight_sum, 1e-6);
    current = max(current + params.sharpness * (current - mean / count), vec3<f32>(0.0));
    // What covers a reactive pixel was drawn at its centre, unjittered:
    // its own texel holds it as it is.
    var reactive = 0.0;
    if params.has_reactive != 0u {
        reactive = saturate(textureSampleLevel(reactive_tex, linear_clamp, uv, 0.0).r);
    }
    current = mix(current, max(center.rgb, vec3<f32>(0.0)), reactive);

    // The motion of the surface closest to the camera in the 3x3, so an
    // edge moving over the background carries its own history with it.
    var motion = vec2<f32>(0.0);
    if params.has_motion != 0u {
        motion = textureLoad(motion_tex, closest, 0).xy;
    }
    if all(motion == vec2<f32>(0.0)) {
        let closest_uv = (vec2<f32>(closest) + 0.5) * params.texel_size;
        motion = camera_motion_between(
            params.inv_view_proj,
            params.unjittered_view_proj,
            params.prev_view_proj,
            params.camera_position,
            params.perspective != 0u,
            closest_uv,
            closest_depth,
        );
    }
    let history_uv = uv - motion;
    let on_screen = all(history_uv >= vec2<f32>(0.0)) && all(history_uv <= vec2<f32>(1.0));
    if params.history_valid == 0u || !on_screen {
        return vec4<f32>(max(center.rgb, vec3<f32>(0.0)), center.a);
    }

    var history: vec3<f32>;
    if params.quality == QUALITY_LOW {
        history = history_tap(history_uv);
    } else {
        history = sample_history_catmull_rom(history_uv);
    }
    history = max(history * params.exposure_ratio, vec3<f32>(0.0));

    if high {
        let mu = moment1 / count;
        let sigma = sqrt(max(moment2 / count - mu * mu, vec3<f32>(0.0)));
        let lo = max(mu - VARIANCE_GAMMA * sigma, box_min);
        let hi = min(mu + VARIANCE_GAMMA * sigma, box_max);
        history = max(ycocg_to_rgb(clip_to_box(lo, hi, rgb_to_ycocg(history))), vec3<f32>(0.0));
    } else {
        history = clamp(history, box_min, box_max);
    }

    // Weighed down by brightness, so a lone bright sample does not flicker.
    let frame_weight = params.current_frame_weight
        * select(1.0, nearest_weight, params.upscale != 0u);
    let current_weight =
        frame_weight / (1.0 + params.anti_flicker * luminance(current));
    let history_weight =
        (1.0 - frame_weight) / (1.0 + params.anti_flicker * luminance(history));
    let resolved = (current * current_weight + history * history_weight)
        / max(current_weight + history_weight, 1e-6);
    return vec4<f32>(mix(resolved, current, reactive), center.a);
}
