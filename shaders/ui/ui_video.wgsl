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
    // Linear RGB in the source's primaries to linear RGB in the output space.
    // The identity for the canonical profile, which is most clips.
    gamut_conversion_matrix: mat3x3<f32>,
    // (a, b, g, k) for the curve the samples are encoded with. The output
    // curve is not here: an sRGB render target encodes on write.
    src_transfer_function: vec4<f32>,
    // Quad coordinate to plane coordinate. Two transforms are folded into it
    // on the CPU: the authored fit -- contain, cover, stretch, native, and the
    // alignment inside the slack -- and the media's own display transform,
    // which is a quarter turn, a mirror, and a crop. Composing them there
    // rather than here is what keeps this a single multiply whichever of the
    // two moved, and why a rotated clip costs the same as an upright one.
    //
    // Last in the struct because a mat3x2 is 8-aligned where everything above
    // is 16-aligned, so the eight spare bytes land in the tail instead of
    // between two fields.
    sample_transform: mat3x2<f32>,
}

@group(0) @binding(0) var<uniform> view: mat4x4<f32>;
@group(0) @binding(1) var<storage, read> instances: array<UiImageInstance>;
@group(1) @binding(0) var y_plane: texture_2d<f32>;
@group(1) @binding(1) var cb_plane: texture_2d<f32>;
@group(1) @binding(2) var cr_plane: texture_2d<f32>;
@group(1) @binding(3) var plane_sampler: sampler;
@group(1) @binding(4) var<uniform> video: UiVideoColor;

// Undo the source's own transfer curve, given as (a, b, g, k): encoding is
// k * linear below b and a * pow(linear, 1/g) - (a - 1) at or above it, so the
// breakpoint in the encoded domain is k * b. These are the parameters
// wgpu::ExternalTextureTransferFunction publishes, so a source curve travels
// here as four floats and the shader names no curve of its own.
//
// Three R8Unorm planes carry no colour space, which is what makes this the
// only place the curve exists: the packed-RGBA path it replaced let an
// Rgba8UnormSrgb texture decide silently, and always the same way.
fn transfer_to_linear(c: vec3<f32>, tf: vec4<f32>) -> vec3<f32> {
    let a = tf.x;
    let b = tf.y;
    let g = tf.z;
    let k = tf.w;
    let linear_lo = c / k;
    let linear_hi = pow(max(c + (a - 1.0), vec3<f32>(0.0)) / a, vec3<f32>(g));
    return select(linear_hi, linear_lo, c < vec3<f32>(k * b));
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
    let uv = video.sample_transform * vec3<f32>(in.uv, 1.0);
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
    // Encoded source colour, then linear source light, then linear output
    // light. A wide-gamut source can name colours the output has no way to
    // show, and the clamp is what decides between them -- clipping, which is
    // the same answer the display would give.
    let linear = clamp(
        video.gamut_conversion_matrix * transfer_to_linear(encoded, video.src_transfer_function),
        vec3<f32>(0.0),
        vec3<f32>(1.0),
    );
    return encode_target(vec4<f32>(linear, 1.0) * in.color);
}
