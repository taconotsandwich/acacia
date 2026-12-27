// ui/ui_image.wgsl - Packed and planar images through the UI image pipeline

#import "ui_common.wgsl"

struct UIImageInstance {
    position: vec2<f32>,
    size: vec2<f32>,
    uv_min: vec2<f32>,
    uv_max: vec2<f32>,
    color: vec4<f32>,
    tile_origin: vec2<f32>,
    tile_size: vec2<f32>,
    tile_spacing: vec2<f32>,
    repeat_mode: vec2<u32>,
    corner_radii_x: vec4<f32>,
    corner_radii_y: vec4<f32>,
}

@group(0) @binding(0) var<uniform> view: mat4x4<f32>;
@group(0) @binding(1) var<storage, read> instances: array<UIImageInstance>;
#ifdef PLANAR_YUV
#define YUV_SAMPLING
#endif
#ifdef NV12_YUV
#define YUV_SAMPLING
#endif
#ifdef YUV_SAMPLING
struct UIPlanarColor {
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

#ifdef PLANAR_YUV
@group(1) @binding(0) var y_plane: texture_2d<f32>;
@group(1) @binding(1) var cb_plane: texture_2d<f32>;
@group(1) @binding(2) var cr_plane: texture_2d<f32>;
@group(1) @binding(3) var plane_sampler: sampler;
@group(1) @binding(4) var<uniform> video: UIPlanarColor;
#else
@group(1) @binding(0) var y_plane: texture_2d<f32>;
@group(1) @binding(1) var uv_plane: texture_2d<f32>;
@group(1) @binding(2) var plane_sampler: sampler;
@group(1) @binding(3) var<uniform> video: UIPlanarColor;
#endif
fn transfer_to_linear(c: vec3<f32>, tf: vec4<f32>) -> vec3<f32> {
    let a = tf.x;
    let b = tf.y;
    let g = tf.z;
    let k = tf.w;
    let linear_lo = c / k;
    let linear_hi = pow(max(c + (a - 1.0), vec3<f32>(0.0)) / a, vec3<f32>(g));
    return select(linear_hi, linear_lo, c < vec3<f32>(k * b));
}

fn sample_image(coordinate: vec2<f32>, coordinate_dx: vec2<f32>, coordinate_dy: vec2<f32>) -> vec4<f32> {
    let uv = video.sample_transform * vec3<f32>(coordinate, 1.0);
    if any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0)) { discard; }
    // A derivative moves with the transform's linear part only.
    let to_plane = mat2x2<f32>(video.sample_transform[0], video.sample_transform[1]);
    let uv_dx = to_plane * coordinate_dx;
    let uv_dy = to_plane * coordinate_dy;
#ifdef PLANAR_YUV
    let yuv = vec4<f32>(
        textureSampleGrad(y_plane, plane_sampler, uv, uv_dx, uv_dy).r,
        textureSampleGrad(cb_plane, plane_sampler, uv, uv_dx, uv_dy).r,
        textureSampleGrad(cr_plane, plane_sampler, uv, uv_dx, uv_dy).r,
        1.0,
    );
#else
    let chroma = textureSampleGrad(uv_plane, plane_sampler, uv, uv_dx, uv_dy).rg;
    let yuv = vec4<f32>(
        textureSampleGrad(y_plane, plane_sampler, uv, uv_dx, uv_dy).r,
        chroma.x,
        chroma.y,
        1.0,
    );
#endif
    let encoded = clamp((video.yuv_conversion_matrix * yuv).rgb, vec3<f32>(0.0), vec3<f32>(1.0));
    let linear = clamp(video.gamut_conversion_matrix * transfer_to_linear(encoded, video.src_transfer_function),
        vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(linear, 1.0);
}
#else
@group(1) @binding(0) var image_texture: texture_2d<f32>;
@group(1) @binding(1) var image_sampler: sampler;
fn sample_image(uv: vec2<f32>, uv_dx: vec2<f32>, uv_dy: vec2<f32>) -> vec4<f32> {
    return textureSampleGrad(image_texture, image_sampler, uv, uv_dx, uv_dy);
}
#endif

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) local_position: vec2<f32>,
    @location(1) @interpolate(flat) instance_id: u32,
}

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> VertexOutput {
    let instance_id = idx / 6u;
    let inst = instances[instance_id];
    let corner = quad_corner(idx);

    let world_pos = inst.position + corner * inst.size;
    var out: VertexOutput;
    out.clip_position = view * vec4<f32>(world_pos, 0.0, 1.0);
    out.local_position = corner * inst.size;
    out.instance_id = instance_id;
    return out;
}

fn tile_coordinate(
    coordinate: f32,
    origin: f32,
    size: f32,
    spacing: f32,
    repeat_mode: u32,
) -> f32 {
    if size <= 0.0 {
        return -1.0;
    }
    if repeat_mode == 0u {
        if coordinate < origin || coordinate >= origin + size {
            return -1.0;
        }
        return (coordinate - origin) / size;
    }

    let stride = size + spacing;
    if stride <= 0.0 {
        return -1.0;
    }
    let relative = coordinate - origin;
    let within_stride = relative - floor(relative / stride) * stride;
    if within_stride >= size {
        return -1.0;
    }
    return within_stride / size;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let inst = instances[in.instance_id];
    // The mip level follows the image's scale on screen, so its derivatives
    // come from the image coordinate before the tile wrap below, and before
    // any pixel is discarded. The wrapped coordinate jumps at every tile edge
    // and is a sentinel outside the tile, so derivatives taken from it chose
    // the smallest mip next to each edge and drew a line of the image's
    // average colour along it.
    let unwrapped_uv = mix(
        inst.uv_min,
        inst.uv_max,
        (in.local_position - inst.tile_origin) / inst.tile_size,
    );
    let uv_dx = dpdx(unwrapped_uv);
    let uv_dy = dpdy(unwrapped_uv);
    let p_dx = dpdx(in.local_position);
    let p_dy = dpdy(in.local_position);
    let d_outer = sdf_elliptical_rounded_rect(
        in.local_position,
        inst.size,
        inst.corner_radii_x,
        inst.corner_radii_y,
    );
    let px = elliptical_rounded_rect_px(
        in.local_position,
        inst.size,
        inst.corner_radii_x,
        inst.corner_radii_y,
        p_dx,
        p_dy,
    );
    let tile_uv = vec2<f32>(
        tile_coordinate(
            in.local_position.x,
            inst.tile_origin.x,
            inst.tile_size.x,
            inst.tile_spacing.x,
            inst.repeat_mode.x,
        ),
        tile_coordinate(
            in.local_position.y,
            inst.tile_origin.y,
            inst.tile_size.y,
            inst.tile_spacing.y,
            inst.repeat_mode.y,
        ),
    );
    if tile_uv.x < 0.0 || tile_uv.y < 0.0 {
        discard;
    }
    let has_radii = any((inst.corner_radii_x * inst.corner_radii_y) > vec4<f32>(0.0));
    let corner_alpha = select(1.0, clamp(0.5 - d_outer / px, 0.0, 1.0), has_radii);
    let uv = mix(inst.uv_min, inst.uv_max, tile_uv);
    let tex_color = sample_image(uv, uv_dx, uv_dy);
    let tinted = tex_color * inst.color;
    return encode_target(vec4<f32>(tinted.rgb, tinted.a * corner_alpha));
}
