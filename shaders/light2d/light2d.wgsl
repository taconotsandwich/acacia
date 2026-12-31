// light2d/light2d.wgsl — Fullscreen 2D ambient, directional, point, and spot lighting.
//
// Both vs_main and fs_main live here so they can be loaded as a single
// wgpu::ShaderModule, following the convention in `shaders/post/`.
//
// Bindings:
//   group(0) binding(0) — sprite_color texture (sampled)
//   group(0) binding(1) — sprite_color sampler (shared with normal)
//   group(0) binding(2) — sprite_normal texture (sampled)
//   group(0) binding(3) — shadow_map_2d texture (256 × 16, R32Float, sampled via textureLoad)
//   group(0) binding(4) — cookie_atlas_2d texture (Rgba16Float, `LightCookies2D`)
//   group(0) binding(5) — cookie_sampler_2d (linear, clamped)
//   group(1) binding(0) — LightBuffer2D storage buffer (read-only)
//   group(2) binding(0) — LightViewUniform (cam_uniform, background, pixel_grid)
//
// Types inlined here; must stay in sync with `GpuLight2D` in
// `crates/acacia-light2d/src/light_buffer.rs`.
//
// `sprite_color` holds premultiplied linear light. The pass lights it in
// linear light, and `TARGET_NEEDS_SRGB_ENCODE` encodes the result for a target
// whose format does not encode on store.
//
// Shadow encoding: `light.spot_angles[1]` carries the shadow-map row index
// for point and spot lights — `-1.0` when not shadow-casting, otherwise
// `0.0..15.0` — and `light.shadow_cone` carries `[shadow_strength,
// shadow_softness, cos(inner_angle), cos(outer_angle)]`.
// See `crates/acacia-light2d/src/frame_prep.rs`.

// -- 2D light types --------------------------------------------------------

#import "../fullscreen.wgsl"
#import "../common/color.wgsl"
#import "types.wgsl"

// -- Bindings --------------------------------------------------------------

@group(0) @binding(0) var sprite_color_texture: texture_2d<f32>;
@group(0) @binding(1) var sprite_color_sampler: sampler;
@group(0) @binding(2) var sprite_normal_texture: texture_2d<f32>;
@group(0) @binding(3) var shadow_map_2d: texture_2d<f32>;
@group(0) @binding(4) var cookie_atlas_2d: texture_2d<f32>;
@group(0) @binding(5) var cookie_sampler_2d: sampler;

@group(1) @binding(0) var<storage, read> light_buffer: LightBuffer2D;

// Group 2: per-frame camera viewport uniform for world-position reconstruction,
// clearing background, and world art-pixel grid snapping/dithering.
//
// `cam_uniform` = [cam_x, cam_y, half_w, half_h] in world units. The
// fragment shader uses this to convert each fragment's screen-space UV back
// into a world-space position for point-light distance calculations:
//   world_x = cam_x + (uv.x * 2 - 1) * half_w
//   world_y = cam_y + (1 - uv.y * 2) * half_h
// `pixel_grid` = [origin_x, origin_y, snap_step, dither_step].
struct LightViewUniform {
    cam_uniform: vec4<f32>,
    background: vec4<f32>,
    pixel_grid: vec4<f32>,
};
@group(2) @binding(0) var<uniform> view_2d: LightViewUniform;

#import "evaluate.wgsl"

// -- Fragment stage --------------------------------------------------------

// `color`, premultiplied linear light, as the target stores it. A target that
// does not encode on store gets the encoded colour, premultiplied again so the
// blend still lays it over what the target holds.
fn target_color(color: vec4<f32>) -> vec4<f32> {
#ifdef TARGET_NEEDS_SRGB_ENCODE
    if (color.a <= 0.0) {
        return vec4<f32>(linear_to_srgb(color.rgb), color.a);
    }
    return vec4<f32>(linear_to_srgb(color.rgb / color.a) * color.a, color.a);
#else
    return color;
#endif
}

// Camera clears store straight RGB, including when their alpha is below
// one. Compose the premultiplied sprites over that clear in the target's
// blend space, matching attachment clear followed by sprite blending.
fn over_background(color: vec4<f32>) -> vec4<f32> {
    var background = view_2d.background;
#ifdef TARGET_NEEDS_SRGB_ENCODE
    background = vec4<f32>(linear_to_srgb(background.rgb), background.a);
#endif
    return target_color(color) + background * (1.0 - color.a);
}

@fragment
fn fs_main(in: FullscreenOutput) -> @location(0) vec4<f32> {
    let sprite = textureSample(sprite_color_texture, sprite_color_sampler, in.uv);
    let count = light_buffer.count;
    if (count == 0u || sprite.a <= 0.0) {
        return over_background(sprite);
    }

    // sprite_normal is `Rgba16Float`: `.xyz` holds the normalized view-space
    // normal (re-normalized with a zero-length guard so passes that leave
    // attachment 1 as (0, 0, 0, 0) fall back to flat (0, 0, 1)), and `.a`
    // holds the exact integer SortLayer index (0..=255) read via textureLoad
    // so adjacent layers never bilinearly interpolate.
    // The target holds one mip level, and the return above leaves the control
    // flow varying, which implicit derivatives do not allow.
    let normal_sample = textureSampleLevel(sprite_normal_texture, sprite_color_sampler, in.uv, 0.0);
    let normal_len_sq = dot(normal_sample.xyz, normal_sample.xyz);
    let view_normal = select(
        vec3<f32>(0.0, 0.0, 1.0),
        normal_sample.xyz * inverseSqrt(max(normal_len_sq, 1e-8)),
        normal_len_sq > 1e-8,
    );
    let normal_dims = vec2<i32>(textureDimensions(sprite_normal_texture, 0));
    let normal_coord = clamp(
        vec2<i32>(floor(in.uv * vec2<f32>(normal_dims))),
        vec2<i32>(0, 0),
        max(normal_dims - vec2<i32>(1, 1), vec2<i32>(0, 0)),
    );
    let layer_raw = textureLoad(sprite_normal_texture, normal_coord, 0).a;
    let surface_sort_layer = u32(clamp(round(layer_raw), 0.0, 255.0));

    let raw_frag_world = view_2d.cam_uniform.xy + vec2<f32>(
        in.uv.x * 2.0 - 1.0, 1.0 - in.uv.y * 2.0) * view_2d.cam_uniform.zw;
    let snap_step = view_2d.pixel_grid.z;
    var frag_world = raw_frag_world;
    if (snap_step > 0.0) {
        let grid_cell = floor((raw_frag_world - view_2d.pixel_grid.xy) / snap_step);
        frag_world = view_2d.pixel_grid.xy + (grid_cell + vec2<f32>(0.5, 0.5)) * snap_step;
    }
    let dither_step = view_2d.pixel_grid.w;
    var dither_cell: vec2<i32>;
    if (dither_step > 0.0) {
        // Add a 1/64-step bias (matching camera snap) so texel centres on whole
        // steps in odd unsnapped views do not flip between cells on f32 noise.
        dither_cell = vec2<i32>(floor(frag_world / dither_step + vec2<f32>(1.0 / 64.0)));
    } else {
        dither_cell = vec2<i32>(floor(in.position.xy));
    }
    let lit = evaluate_light_2d(sprite.rgb, view_normal, frag_world, dither_cell, surface_sort_layer);

    return over_background(vec4<f32>(lit, sprite.a));
}
