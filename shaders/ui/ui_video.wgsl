// ui/ui_video.wgsl - planar YUV video surfaces for the UI

// Same instance layout as ui_image.wgsl: a video surface is an image quad that
// happens to sample three planes instead of one, so it batches identically and
// only the fragment stage differs.
struct UiImageInstance {
    position: vec2<f32>,
    size: vec2<f32>,
    uv_min: vec2<f32>,
    uv_max: vec2<f32>,
    color: vec4<f32>,
}

// Column-major, matching wgpu::ExternalTextureDescriptor's field of the same
// name, so adopting that type later needs no reinterpretation here.
struct UiVideoColor {
    yuv_conversion_matrix: mat4x4<f32>,
    // (scale_x, scale_y, offset_x, offset_y), taking a quad coordinate to a
    // picture coordinate. This is what contain, cover, stretch and native all
    // reduce to: a scale and an offset per axis. Rotation and flip would make
    // it an affine, and that is Lane 7's change rather than this one's.
    sample_transform: vec4<f32>,
}

@group(0) @binding(0) var<uniform> view: mat4x4<f32>;
@group(0) @binding(1) var<storage, read> instances: array<UiImageInstance>;
@group(1) @binding(0) var y_plane: texture_2d<f32>;
@group(1) @binding(1) var cb_plane: texture_2d<f32>;
@group(1) @binding(2) var cr_plane: texture_2d<f32>;
@group(1) @binding(3) var plane_sampler: sampler;
@group(1) @binding(4) var<uniform> video: UiVideoColor;

// The transfer function, applied explicitly rather than by asking the sampler
// to treat the texture as sRGB. Three R8Unorm planes carry no colour space of
// their own, so this is the only place the curve is named -- which is the
// point: the packed-RGBA path it replaces let an Rgba8UnormSrgb texture make
// this decision silently.
fn transfer_to_linear(c: vec3<f32>) -> vec3<f32> {
    let cutoff = vec3<f32>(0.04045);
    let linear_lo = c / 12.92;
    let linear_hi = pow((max(c, vec3<f32>(0.0)) + 0.055) / 1.055, vec3<f32>(2.4));
    return select(linear_hi, linear_lo, c <= cutoff);
}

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
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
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
    let uv = mix(inst.uv_min, inst.uv_max, corner);

    var out: VertexOutput;
    out.clip_position = view * vec4<f32>(world_pos, 0.0, 1.0);
    out.uv = uv;
    out.color = inst.color;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    // The bars a `contain` fit leaves are not geometry: they are the fragments
    // whose picture coordinate falls outside the picture. Discarding rather
    // than clamping is what keeps the sampler from smearing the edge row
    // across them.
    let uv = in.uv * video.sample_transform.xy + video.sample_transform.zw;
    if (any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0))) {
        discard;
    }

    // Each plane is sized to its own visible extent, so the chroma planes take
    // the same normalized coordinate as luma and the sampler does the 2x
    // upsampling. Nothing here has to know the decoder's row padding.
    let luma = textureSample(y_plane, plane_sampler, uv).r;
    let cb = textureSample(cb_plane, plane_sampler, uv).r;
    let cr = textureSample(cr_plane, plane_sampler, uv).r;

    let encoded = clamp(
        (video.yuv_conversion_matrix * vec4<f32>(luma, cb, cr, 1.0)).rgb,
        vec3<f32>(0.0),
        vec3<f32>(1.0),
    );
    let linear = transfer_to_linear(encoded);
    return encode_target(vec4<f32>(linear, 1.0) * in.color);
}
