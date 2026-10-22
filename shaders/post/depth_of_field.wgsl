// post/depth_of_field.wgsl - Depth of field from a thin lens.
//
// fs_setup halves the scene colour and stores each half-resolution
// texel's circle of confusion in alpha, fs_gather spreads each texel over
// the aperture's shape as wide as its circle of confusion, and
// fs_composite blends the
// gathered colour over the full-resolution scene where it is out of
// focus. A circle of confusion is a signed radius as a fraction of the
// view height: negative in front of the plane in focus, positive behind.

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

struct DepthOfFieldParams {
    // The circle of confusion of a point at distance z is
    // coc_scale * (1 - focus_distance / z).
    coc_scale: f32,
    focus_distance: f32,
    // The largest circle of confusion radius, as a fraction of the height.
    max_radius: f32,
    near: f32,
    far: f32,
    // The aperture's straight sides, or 0 for a round aperture.
    blade_count: u32,
    // The angle in the texture, whose y runs down, at which the gather
    // reaches a corner of its shape.
    blade_angle: f32,
    _padding: f32,
};

// The colour each pass reads: the scene for fs_setup, the half-resolution
// scene for fs_gather and the gathered colour for fs_composite.
@group(0) @binding(0) var color_tex: texture_2d<f32>;
@group(0) @binding(1) var depth_tex: texture_depth_2d;
@group(0) @binding(2) var linear_sampler: sampler;
@group(0) @binding(3) var<uniform> params: DepthOfFieldParams;

const GOLDEN_ANGLE: f32 = 2.39996323;
const PI: f32 = 3.14159265;
// The most taps a gather takes: one for each two half-resolution pixels
// of the largest disc, up to this many.
const MAX_TAPS: u32 = 96u;

// The distance along the view axis of a point at `depth`, which is 0 at
// the near plane and 1 at the far one.
fn view_distance(depth: f32) -> f32 {
    return params.near * params.far / (params.far - depth * (params.far - params.near));
}

fn circle_of_confusion(depth: f32) -> f32 {
    let z = view_distance(depth);
    let coc = params.coc_scale * (1.0 - params.focus_distance / z);
    return clamp(coc, -params.max_radius, params.max_radius);
}

// The scene colour of each 2x2 block, and the circle of confusion of its
// nearest point, so a sharp edge in front keeps its blocks in focus.
@fragment
fn fs_setup(in: FullscreenOutput) -> @location(0) vec4<f32> {
    let last = vec2<i32>(textureDimensions(color_tex)) - 1;
    let base = vec2<i32>(in.position.xy) * 2;
    var color = vec3<f32>(0.0);
    var depth = 1.0;
    for (var i = 0; i < 4; i = i + 1) {
        let texel = min(base + vec2<i32>(i & 1, i >> 1u), last);
        color = color + textureLoad(color_tex, texel, 0).rgb;
        depth = min(depth, textureLoad(depth_tex, texel, 0));
    }
    return vec4<f32>(color * 0.25, circle_of_confusion(depth));
}

// How far the gather's shape reaches along `angle`, as a fraction of the
// circle through its corners: all of it for a round aperture, and for one
// of straight sides all of it at a corner and cos(pi / sides) midway
// between two.
fn aperture_reach(angle: f32) -> f32 {
    if params.blade_count < 3u {
        return 1.0;
    }
    let sector = 2.0 * PI / f32(params.blade_count);
    let turn = angle - params.blade_angle;
    let within = turn - sector * floor(turn / sector) - 0.5 * sector;
    return cos(0.5 * sector) / cos(within);
}

// Gather the half-resolution texels whose shapes cover this one, out to
// the largest radius. The taps fill the gather's shape on a golden-angle
// spiral; a tap's reach is the radius of the shape whose edge it lies on,
// which the radius of the texel it lands on must reach to cover this one.
// A texel behind this one spreads over it no further than twice this
// one's own radius, so what is sharp in front never takes the blur of what
// is behind it; one in front spreads its whole shape. Alpha is the blur
// this texel ends up with: its own radius, or the largest of the shapes in
// front covering it.
@fragment
fn fs_gather(in: FullscreenOutput) -> @location(0) vec4<f32> {
    let dims = vec2<f32>(textureDimensions(color_tex));
    let texel_size = 1.0 / dims;
    let center = textureSampleLevel(color_tex, linear_sampler, in.uv, 0.0);
    let center_coc = center.a * dims.y;
    let center_size = abs(center_coc);
    let max_size = params.max_radius * dims.y;
    let taps = min(u32(ceil(PI * max_size * max_size * 0.5)), MAX_TAPS);

    var color = center.rgb;
    var total = 1.0;
    var blur = center_size;
    for (var i = 0u; i < taps; i = i + 1u) {
        let reach = max_size * sqrt((f32(i) + 0.5) / f32(taps));
        let angle = f32(i) * GOLDEN_ANGLE;
        let offset = vec2<f32>(cos(angle), sin(angle)) * reach * aperture_reach(angle);
        let tap = textureSampleLevel(color_tex, linear_sampler, in.uv + offset * texel_size, 0.0);
        let tap_coc = tap.a * dims.y;
        var tap_size = abs(tap_coc);
        if tap_coc > center_coc {
            tap_size = min(tap_size, center_size * 2.0);
        }
        let cover = smoothstep(reach - 0.5, reach + 0.5, tap_size);
        color = color + mix(color / total, tap.rgb, cover);
        total = total + 1.0;
        if tap_coc < center_coc {
            blur = max(blur, tap_size * cover);
        }
    }
    return vec4<f32>(color / total, blur / dims.y);
}

// The gathered colour of this pixel, with how much of it to lay over the
// scene in alpha: none where the pixel is in focus, all of it where it is
// blurred by two pixels or more. The four half-resolution texels around
// the pixel count by how close their blur is to its own, so an edge
// between a sharp and a blurred surface takes no colour across it.
@fragment
fn fs_composite(in: FullscreenOutput) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(in.position.xy);
    let height = f32(textureDimensions(depth_tex).y);
    let own = abs(circle_of_confusion(textureLoad(depth_tex, pixel, 0))) * height;

    let half_dims = vec2<i32>(textureDimensions(color_tex));
    let position = in.uv * vec2<f32>(half_dims) - 0.5;
    let origin = vec2<i32>(floor(position));
    let fraction = position - floor(position);
    var color = vec3<f32>(0.0);
    var blur = 0.0;
    var total = 0.0;
    for (var i = 0; i < 4; i = i + 1) {
        let corner = vec2<i32>(i & 1, i >> 1u);
        let texel = clamp(origin + corner, vec2<i32>(0), half_dims - 1);
        let tap = textureLoad(color_tex, texel, 0);
        let along = mix(1.0 - fraction, fraction, vec2<f32>(corner));
        let tap_blur = tap.a * height;
        let difference = tap_blur - own;
        let weight = along.x * along.y / (1.0 + 4.0 * difference * difference) + 1e-5;
        color = color + tap.rgb * weight;
        blur = blur + tap_blur * weight;
        total = total + weight;
    }
    let amount = smoothstep(0.5, 2.0, max(own, blur / total));
    return vec4<f32>(color / total, amount);
}
