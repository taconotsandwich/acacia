// light2d/light2d.wgsl — Fullscreen 2D ambient + directional + point lighting.
//
// Both vs_main and fs_main live here so they can be loaded as a single
// wgpu::ShaderModule, following the convention in `shaders/post/`.
//
// Bindings:
//   group(0) binding(0) — sprite_color texture (sampled)
//   group(0) binding(1) — sprite_color sampler (shared with normal)
//   group(0) binding(2) — sprite_normal texture (sampled)
//   group(0) binding(3) — shadow_map_2d texture (256 × 16, R32Float, sampled via textureLoad)
//   group(1) binding(0) — LightBuffer2D storage buffer (read-only)
//   group(2) binding(0) — LightViewUniform (cam_uniform for world-pos reconstruction)
//
// Types inlined here; must stay in sync with `GpuLight2D` in
// `crates/acacia-light2d/src/light_buffer.rs`.
//
// `sprite_color` holds premultiplied linear light. The pass lights it in
// linear light, and `TARGET_NEEDS_SRGB_ENCODE` encodes the result for a target
// whose format does not encode on store.
//
// Shadow encoding (Phase 5): `light.spot_angles[1]` carries the shadow-map
// row index for point lights — `-1.0` if the light is not shadow-casting,
// otherwise `0.0..15.0`. See `crates/acacia-light2d/src/frame_prep.rs`.

// -- 2D light types --------------------------------------------------------

#import "types.wgsl"

// -- Bindings --------------------------------------------------------------

@group(0) @binding(0) var sprite_color_texture: texture_2d<f32>;
@group(0) @binding(1) var sprite_color_sampler: sampler;
@group(0) @binding(2) var sprite_normal_texture: texture_2d<f32>;
@group(0) @binding(3) var shadow_map_2d: texture_2d<f32>;

@group(1) @binding(0) var<storage, read> light_buffer: LightBuffer2D;

// Group 2: per-frame camera viewport uniform for world-position reconstruction.
//
// `cam_uniform` = [cam_x, cam_y, half_w, half_h] in world units. The
// fragment shader uses this to convert each fragment's screen-space UV back
// into a world-space position for point-light distance calculations:
//   world_x = cam_x + (uv.x * 2 - 1) * half_w
//   world_y = cam_y + (1 - uv.y * 2) * half_h
struct LightViewUniform {
    cam_uniform: vec4<f32>,
    background: vec4<f32>,
};
@group(2) @binding(0) var<uniform> view_2d: LightViewUniform;

#import "evaluate.wgsl"

// -- Vertex stage ----------------------------------------------------------

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32) -> VertexOutput {
    var out: VertexOutput;
    let x = f32(i32(vertex_index & 1u) * 4 - 1);
    let y = f32(i32(vertex_index & 2u) * 2 - 1);
    out.position = vec4<f32>(x, y, 0.0, 1.0);
    out.uv = vec2<f32>((x + 1.0) * 0.5, (1.0 - y) * 0.5);
    return out;
}

// -- Fragment stage --------------------------------------------------------

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let cutoff = vec3<f32>(0.0031308);
    let srgb_lo = c * 12.92;
    let srgb_hi = 1.055 * pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(srgb_hi, srgb_lo, c <= cutoff);
}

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
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let sprite = textureSample(sprite_color_texture, sprite_color_sampler, in.uv);
    let count = light_buffer.count;
    if (count == 0u || sprite.a <= 0.0) {
        return over_background(sprite);
    }

    // sprite_normal is `Rgba16Float`: the sprite shader writes the normalized
    // view-space normal directly. Re-normalize to absorb any minor precision
    // loss across the attachment + sampler.
    let normal_sample = textureSample(sprite_normal_texture, sprite_color_sampler, in.uv);
    let view_normal = normalize(normal_sample.xyz);

    let frag_world = view_2d.cam_uniform.xy + vec2<f32>(
        in.uv.x * 2.0 - 1.0, 1.0 - in.uv.y * 2.0) * view_2d.cam_uniform.zw;
    let lit = evaluate_light_2d(sprite.rgb, view_normal, frag_world);

    return over_background(vec4<f32>(lit, sprite.a));
}
