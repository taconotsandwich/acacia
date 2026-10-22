// post/volumetric_apply.wgsl - Fog the lit scene by the depth each pixel sees
#import "../common/froxel.wgsl"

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

@group(0) @binding(0) var<uniform> params: FroxelParams;
@group(0) @binding(1) var scene_depth: texture_depth_2d;
@group(0) @binding(2) var volume: texture_3d<f32>;
@group(0) @binding(3) var volume_sampler: sampler;

// Returns the fog between the eye and the pixel's surface: pre-exposed
// inscattered light (rgb) and transmittance (a). The blend state computes
// `hdr * a + rgb`.
@fragment
fn fs_main(in: FullscreenOutput) -> @location(0) vec4<f32> {
    let dims = vec2<f32>(textureDimensions(scene_depth));
    let pixel = vec2<i32>(min(in.uv * dims, dims - 1.0));
    let depth = textureLoad(scene_depth, pixel, 0);
    let ndc = vec4<f32>(in.uv.x * 2.0 - 1.0, 1.0 - in.uv.y * 2.0, depth, 1.0);
    let view_pos = params.inv_proj * ndc;
    let view_depth = -view_pos.z / view_pos.w;

    // Texel z holds the fog up to the far edge of slice z, so the texel
    // center (z + 0.5) / Z sits at slice coordinate z + 1. In front of the
    // first edge, fade from no fog at the eye to the first texel.
    let slices = f32(params.grid_size.z);
    let first_edge = froxel_slice_far(0u, params);
    let first = textureSampleLevel(volume, volume_sampler, vec3<f32>(in.uv, 0.5 / slices), 0.0);
    if view_depth < first_edge {
        return mix(vec4<f32>(0.0, 0.0, 0.0, 1.0), first, max(view_depth, 0.0) / first_edge);
    }
    // A depth at or past the far plane (the sky) takes the whole volume.
    let slice = log(view_depth / params.near) / log(params.far / params.near) * slices;
    let tz = clamp((slice - 0.5) / slices, 0.0, 1.0);
    return textureSampleLevel(volume, volume_sampler, vec3<f32>(in.uv, tz), 0.0);
}
