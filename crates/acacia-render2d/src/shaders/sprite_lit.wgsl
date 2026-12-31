// Sprite render shader — MRT variant emitting color + normal.
//
// Compiled when the sprite pipeline runs under `LightPlugin2D`. Shares vertex,
// uniform, and group(0)/group(1) bindings with `sprite.wgsl`; adds a group(2)
// normal-map texture+sampler (or binding_array under BINDLESS) and a second
// `@location(1)` float normal output (`Rgba16Float`).

#ifdef BINDLESS
enable wgpu_binding_array;
#endif

#import "sprite_common.wgsl"
#ifdef BINDLESS
@group(2) @binding(0) var normal_textures: binding_array<texture_2d<f32>>;
@group(2) @binding(1) var normal_nearest_sampler: sampler;
@group(2) @binding(2) var normal_linear_sampler: sampler;
#else
@group(2) @binding(0) var normal_texture: texture_2d<f32>;
@group(2) @binding(1) var normal_sampler: sampler;
#endif

#ifdef FORWARD_LIGHTING
#import "shaders/light2d/types.wgsl"
@group(3) @binding(0) var<storage, read> light_buffer: LightBuffer2D;
@group(3) @binding(1) var shadow_map_2d: texture_2d<f32>;
@group(3) @binding(2) var cookie_atlas_2d: texture_2d<f32>;
@group(3) @binding(3) var cookie_sampler_2d: sampler;
#import "shaders/light2d/evaluate.wgsl"
#endif

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) tint: vec4<f32>,
    @location(2) region_min: vec2<f32>,
    @location(3) region_max: vec2<f32>,
    @location(4) tangent: vec3<f32>,
    @location(5) bitangent: vec3<f32>,
    @location(6) fill: vec4<f32>,
    @location(7) world_position: vec2<f32>,
    @location(8) @interpolate(flat) sort_layer: u32,
#ifdef BINDLESS
    @location(9) @interpolate(flat) atlas_index: u32,
    @location(10) @interpolate(flat) normal_index: u32,
    @location(11) @interpolate(flat) alpha_straight: u32,
    @location(12) @interpolate(flat) filter_linear: u32,
#endif
};

struct FragmentOutput {
    @location(0) color: vec4<f32>,
    @location(1) normal: vec4<f32>,
};

fn safe_normalize(v: vec3<f32>, fallback: vec3<f32>) -> vec3<f32> {
    let len_sq = dot(v, v);
    if (len_sq <= 0.00000001) {
        return fallback;
    }
    return v * inverseSqrt(len_sq);
}

@vertex
fn vs_main(in: VertexInput, @builtin(instance_index) instance_index: u32) -> VertexOutput {
    let world_pos = sprite_position_snapped(
        in.corner,
        in.pivot,
        in.affine_row0,
        in.affine_row1,
        view.pixel_snap,
    );
    let clip = view.view_projection * vec4<f32>(world_pos, 0.0, 1.0);

    let flip_x = (in.flags_atlas & 1u) != 0u;
    let flip_y = (in.flags_atlas & 2u) != 0u;
    let region_min = in.region_uv.xy;
    let region_max = in.region_uv.zw;
    let uv = sprite_flip_uv(in.uv, region_min, region_max, in.flags_atlas);

    var out: VertexOutput;
    out.clip_position = clip;
    out.uv = uv;
    out.tint = in.color;
    out.region_min = region_min;
    out.region_max = region_max;
    out.fill = in.fill;
    out.world_position = world_pos;

    let flip_sign_x = select(1.0, -1.0, flip_x);
    let flip_sign_y = select(1.0, -1.0, flip_y);
    let tangent_xy = vec2<f32>(in.affine_row0.x, in.affine_row1.x) * flip_sign_x;
    let bitangent_xy = vec2<f32>(in.affine_row0.y, in.affine_row1.y) * flip_sign_y;
    out.tangent = safe_normalize(vec3<f32>(tangent_xy, 0.0), vec3<f32>(1.0, 0.0, 0.0));
    out.bitangent = safe_normalize(vec3<f32>(bitangent_xy, 0.0), vec3<f32>(0.0, 1.0, 0.0));
    out.sort_layer = (in.flags_atlas >> 24u) & 0xFFu;
#ifdef BINDLESS
    let packed_meta = sorted_meta[instance_index];
    out.atlas_index = (in.flags_atlas >> 8u) & 0xFFFFu;
    out.normal_index = packed_meta & 0xFFFFu;
    out.alpha_straight = (packed_meta >> 16u) & 1u;
    out.filter_linear = (packed_meta >> 17u) & 1u;
#else
    let _unused = instance_index;
#endif
    return out;
}

@fragment
#ifdef FORWARD_LIGHTING
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
#else
fn fs_main(in: VertexOutput) -> FragmentOutput {
#endif
#ifdef BINDLESS
    let atlas_size = vec2<f32>(textureDimensions(atlas_textures[in.atlas_index], 0));
    let half_texel = 0.5 / max(atlas_size, vec2<f32>(1.0));
    let uv = clamp(in.uv, in.region_min + half_texel, in.region_max - half_texel);
    let ddx = dpdx(uv);
    let ddy = dpdy(uv);
    var sampled: vec4<f32>;
    var normal_sample: vec4<f32>;
    if (in.filter_linear != 0u) {
        sampled = textureSampleGrad(atlas_textures[in.atlas_index], atlas_linear_sampler, uv, ddx, ddy);
        normal_sample = textureSampleGrad(normal_textures[in.normal_index], normal_linear_sampler, uv, ddx, ddy);
    } else {
        sampled = textureSampleGrad(atlas_textures[in.atlas_index], atlas_nearest_sampler, uv, ddx, ddy);
        normal_sample = textureSampleGrad(normal_textures[in.normal_index], normal_nearest_sampler, uv, ddx, ddy);
    }
#else
    let atlas_size = vec2<f32>(textureDimensions(atlas_texture, 0));
    let half_texel = 0.5 / max(atlas_size, vec2<f32>(1.0));
    let uv = clamp(in.uv, in.region_min + half_texel, in.region_max - half_texel);
    let sampled = textureSample(atlas_texture, atlas_sampler, uv);
    let normal_sample = textureSample(normal_texture, normal_sampler, uv);
#endif

    let tint_linear = vec4<f32>(srgb_to_linear(in.tint.rgb), in.tint.a);
    let tangent_space_normal = normalize(normal_sample.rgb * 2.0 - vec3<f32>(1.0));

    let tangent = safe_normalize(in.tangent, vec3<f32>(1.0, 0.0, 0.0));
    let bitangent = safe_normalize(in.bitangent, vec3<f32>(0.0, 1.0, 0.0));
    let surface_normal = safe_normalize(cross(tangent, bitangent), vec3<f32>(0.0, 0.0, 1.0));
    let view_normal = safe_normalize(
        tangent * tangent_space_normal.x +
        bitangent * tangent_space_normal.y +
        surface_normal * tangent_space_normal.z,
        surface_normal
    );

    let color = sampled.rgb * tint_linear.rgb;
#ifdef BINDLESS
    let fill_premul = sprite_fill_linear_premul(in.fill.rgb, sampled.a);
    let fill_straight = srgb_to_linear(in.fill.rgb);
    let fill_linear = select(fill_premul, fill_straight, in.alpha_straight != 0u);
    let filled = mix(color, fill_linear, in.fill.a);
    let rgb = select(filled * tint_linear.a, filled * (sampled.a * tint_linear.a), in.alpha_straight != 0u);
#else
    let fill_linear = sprite_fill_linear(in.fill.rgb, sampled.a);
    let filled = mix(color, fill_linear, in.fill.a);
#ifdef PREMULTIPLIED_ALPHA
    let rgb = filled * tint_linear.a;
#else
    let rgb = filled;
#endif
#endif
    let out_alpha = sampled.a * tint_linear.a;
#ifdef FORWARD_LIGHTING
    let dither_cell = vec2<i32>(floor(in.clip_position.xy));
    let lit = evaluate_light_2d(rgb, view_normal, in.world_position, dither_cell, in.sort_layer);
    return vec4<f32>(lit, out_alpha);
#else
#ifdef BINDLESS
    let empty_fragment = out_alpha <= 0.0 && all(rgb <= vec3<f32>(0.0));
#else
#ifdef PREMULTIPLIED_ALPHA
    let empty_fragment = out_alpha <= 0.0 && all(rgb <= vec3<f32>(0.0));
#else
    let empty_fragment = out_alpha <= 0.0;
#endif
#endif
    if (empty_fragment) {
        discard;
    }
    var out: FragmentOutput;
    out.color = vec4<f32>(rgb, out_alpha);
    out.normal = vec4<f32>(view_normal, f32(in.sort_layer));
    return out;
#endif
}

@fragment
fn fs_clear() -> FragmentOutput {
    var out: FragmentOutput;
    out.color = vec4<f32>(1.0);
    out.normal = vec4<f32>(0.0);
    return out;
}

@fragment
#ifdef FORWARD_LIGHTING
fn fs_mask(in: VertexOutput) -> @location(0) vec4<f32> {
#else
fn fs_mask(in: VertexOutput) -> FragmentOutput {
#endif
#ifdef BINDLESS
    let sampled = sprite_texel_at(in.atlas_index, in.filter_linear, in.uv, in.region_min, in.region_max);
#else
    let sampled = sprite_texel(in.uv, in.region_min, in.region_max);
#endif
    let cutoff = in.tint.r + in.tint.g / 255.0;
    if (sampled.a <= 0.0 || sampled.a < cutoff) {
        discard;
    }
#ifdef FORWARD_LIGHTING
    return vec4<f32>(0.0);
#else
    var out: FragmentOutput;
    out.color = vec4<f32>(0.0);
    out.normal = vec4<f32>(0.0);
    return out;
#endif
}
