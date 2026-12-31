// 2D skeletal attachment shader with Spine two-color (light + dark) tinting,
// silhouette fill, premultiplied/straight alpha modes, non-sRGB display target
// encoding, and optional MRT deformed tangent-space normal output for Light2D.
//
// Group 0 binding 0 = shared SpriteViewBuffer ViewUniform (camera VP).
// Group 1 binding 0 = atlas or override color texture.
// Group 1 binding 1 = atlas sampler.
// Group 2 binding 0 = normal-map texture (LIT only).
// Group 2 binding 1 = normal-map sampler (LIT only).

#import "shaders/common/view_uniform.wgsl"
#import "shaders/common/color.wgsl"

@group(0) @binding(0) var<uniform> view: ViewUniform;
@group(1) @binding(0) var atlas_texture: texture_2d<f32>;
@group(1) @binding(1) var atlas_sampler: sampler;
#ifdef LIT
@group(2) @binding(0) var normal_texture: texture_2d<f32>;
@group(2) @binding(1) var normal_sampler: sampler;
#endif

struct VertexInput {
    @location(0) world_pos: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) region_bounds: vec4<f32>,
    @location(3) light_color: vec4<f32>,
    @location(4) dark_color: vec4<f32>,
    @location(5) fill_color: vec4<f32>,
    @location(6) tangent_basis: vec4<f32>,
    @location(7) sort_layer: u32,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) region_min: vec2<f32>,
    @location(2) region_max: vec2<f32>,
    @location(3) light_color: vec4<f32>,
    @location(4) dark_color: vec4<f32>,
    @location(5) fill_color: vec4<f32>,
#ifdef LIT
    @location(6) tangent: vec2<f32>,
    @location(7) bitangent: vec2<f32>,
    @location(8) normal_z: f32,
    @location(9) @interpolate(flat) sort_layer: u32,
#endif
};

fn safe_direction_2d(direction: vec2<f32>, fallback: vec2<f32>) -> vec2<f32> {
    let squared = dot(direction, direction);
    if (squared <= 0.00000001) {
        return fallback;
    }
    return direction * inverseSqrt(squared);
}

@vertex
fn vs_main(input: VertexInput) -> VertexOutput {
    var out: VertexOutput;
    out.clip_position = view.view_projection * vec4<f32>(input.world_pos, 0.0, 1.0);
    out.uv = input.uv;
    out.region_min = input.region_bounds.xy;
    out.region_max = input.region_bounds.zw;
    out.light_color = input.light_color;
    out.dark_color = input.dark_color;
    out.fill_color = input.fill_color;
#ifdef LIT
    let tx = input.tangent_basis.xy;
    let by = input.tangent_basis.zw;
    out.tangent = safe_direction_2d(tx, vec2<f32>(1.0, 0.0));
    out.bitangent = safe_direction_2d(by, vec2<f32>(0.0, 1.0));
    let det = tx.x * by.y - tx.y * by.x;
    out.normal_z = select(-1.0, 1.0, det >= 0.0);
    out.sort_layer = input.sort_layer;
#else
    let _unused_tangent = input.tangent_basis;
    let _unused_sort_layer = input.sort_layer;
#endif
    return out;
}

#ifdef LIT
struct FragmentOutput {
    @location(0) color: vec4<f32>,
    @location(1) normal: vec4<f32>,
};
#endif

fn clamped_region_uv(coords: vec2<f32>, region_min: vec2<f32>, region_max: vec2<f32>) -> vec2<f32> {
    let atlas_size = vec2<f32>(textureDimensions(atlas_texture, 0));
    let half_texel = 0.5 / max(atlas_size, vec2<f32>(1.0));
    let center = (region_min + region_max) * 0.5;
    let lo = min(region_min + half_texel, center);
    let hi = max(region_max - half_texel, lo);
    return clamp(coords, lo, hi);
}

#ifdef LIT
@fragment
fn fs_main(input: VertexOutput) -> FragmentOutput {
#else
@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
#endif
    let uv = clamped_region_uv(input.uv, input.region_min, input.region_max);
    let sampled = textureSample(atlas_texture, atlas_sampler, uv);

    let light_rgb = srgb_to_linear(input.light_color.rgb);
    let tint_alpha = input.light_color.a;
    let dark_rgb = srgb_to_linear(input.dark_color.rgb);
    let dark_weight = input.dark_color.a;

#ifdef PREMULTIPLIED_ALPHA
    let complement = max(vec3<f32>(sampled.a) - sampled.rgb, vec3<f32>(0.0));
    let tinted = sampled.rgb * light_rgb + complement * dark_rgb * dark_weight;
#ifdef TARGET_NEEDS_SRGB_ENCODE
    let fill_linear = srgb_to_linear(input.fill_color.rgb * sampled.a);
#else
    let fill_linear = srgb_to_linear(input.fill_color.rgb) * sampled.a;
#endif
    let filled = mix(tinted, fill_linear, input.fill_color.a);
#ifdef TARGET_NEEDS_SRGB_ENCODE
    let encoded = linear_to_srgb(filled);
#else
    let encoded = filled;
#endif
    let out_rgb = encoded * tint_alpha;
#else
    let complement = max(vec3<f32>(1.0) - sampled.rgb, vec3<f32>(0.0));
    let tinted = sampled.rgb * light_rgb + complement * dark_rgb * dark_weight;
    let fill_linear = srgb_to_linear(input.fill_color.rgb);
    let filled = mix(tinted, fill_linear, input.fill_color.a);
#ifdef TARGET_NEEDS_SRGB_ENCODE
    let encoded = linear_to_srgb(filled);
#else
    let encoded = filled;
#endif
    let out_rgb = encoded * (sampled.a * tint_alpha);
#endif

    let out_alpha = sampled.a * tint_alpha;
    let result = vec4<f32>(out_rgb, out_alpha);

#ifdef LIT
    if (out_alpha <= 0.0 && all(out_rgb <= vec3<f32>(0.0))) {
        discard;
    }
    let normal_sample = textureSample(normal_texture, normal_sampler, uv);
    let tangent_normal = normal_sample.rgb * 2.0 - vec3<f32>(1.0);
    let tangent = safe_direction_2d(input.tangent, vec2<f32>(1.0, 0.0));
    let bitangent = safe_direction_2d(input.bitangent, vec2<f32>(0.0, 1.0));
    let mapped = vec3<f32>(
        tangent * tangent_normal.x + bitangent * tangent_normal.y,
        tangent_normal.z * input.normal_z,
    );
    let squared = dot(mapped, mapped);
    var view_normal = vec3<f32>(0.0, 0.0, 1.0);
    if (squared > 0.00000001) {
        view_normal = mapped * inverseSqrt(squared);
    }
    var output: FragmentOutput;
    output.color = result;
    output.normal = vec4<f32>(view_normal, f32(input.sort_layer));
    return output;
#else
    return result;
#endif
}
