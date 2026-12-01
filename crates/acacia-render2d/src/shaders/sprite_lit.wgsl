// Sprite render shader — MRT variant emitting color + normal.
//
// Compiled when the sprite pipeline runs under `LightPlugin2D`. Shares vertex,
// uniform, and group(0)/group(1) bindings with `sprite.wgsl`; adds a group(2)
// normal-map texture+sampler and a second `@location(1)` float normal output
// (Rgba16Float; the spec calls for Rgba8Snorm, but wgpu's render-attachment
// support for Rgba8Snorm isn't reliable across backends — see SPRITE_NORMAL_FORMAT).
//
// Vertex slot 0 = shared unit quad (positions in [0, 1], uv in [0, 1]).
// Vertex slot 1 = per-instance SpriteInstance (see src/instance.rs).
//
// Group 0 binding 0 = view-projection uniform (mat4x4).
// Group 1 binding 0 = atlas color texture, binding 1 = atlas sampler.
// Group 2 binding 0 = normal-map texture, binding 1 = normal-map sampler.
//
// Tangent-space convention for axis-aligned sprite quads: tangent = (+X),
// bitangent = (+Y), surface normal = (+Z out of screen). A sampled tangent-
// space normal of (0, 0, 1) (i.e. neutral) maps to view-space (+Z), matching
// the implicit normal a non-normal-mapped sprite would emit.
//
// The color output is linear light, whatever the attachment's format: the
// `light2d` pass lights it and encodes the result for its own target.

#import "sprite_common.wgsl"
@group(2) @binding(0) var normal_texture: texture_2d<f32>;
@group(2) @binding(1) var normal_sampler: sampler;

#ifdef FORWARD_LIGHTING
#import "shaders/light2d/types.wgsl"
@group(3) @binding(0) var<storage, read> light_buffer: LightBuffer2D;
@group(3) @binding(1) var shadow_map_2d: texture_2d<f32>;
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
fn vs_main(in: VertexInput) -> VertexOutput {
    let world_pos = sprite_position(in.corner, in.pivot, in.affine_row0, in.affine_row1);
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
    return out;
}

@fragment
#ifdef FORWARD_LIGHTING
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
#else
fn fs_main(in: VertexOutput) -> FragmentOutput {
#endif
    let atlas_size = vec2<f32>(textureDimensions(atlas_texture, 0));
    let half_texel = 0.5 / max(atlas_size, vec2<f32>(1.0));
    let uv = clamp(in.uv, in.region_min + half_texel, in.region_max - half_texel);
    let sampled = textureSample(atlas_texture, atlas_sampler, uv);

    let tint_linear = vec4<f32>(srgb_to_linear(in.tint.rgb), in.tint.a);

    // Normal sample. The normal map is bound at group(2). When no per-sprite
    // normal map is authored, the frame-prep step binds a 1×1 neutral texture
    // encoding (0.5, 0.5, 1.0), so the decoded tangent-space normal is
    // (0, 0, 1) — equivalent to an unmapped sprite.
    //
    // The atlas-region UV is reused: the importer guarantees the normal map
    // shares the color atlas's packing rect when present, and the neutral
    // fallback is 1×1 so the UV is irrelevant.
    let normal_sample = textureSample(normal_texture, normal_sampler, uv);
    let tangent_space_normal = normalize(normal_sample.rgb * 2.0 - vec3<f32>(1.0));

    // Build a per-instance tangent basis from the affine transform. This keeps
    // normal maps coherent for rotated, scaled, and UV-flipped sprites. The
    // attachment stores the floats directly (no encoding); the downstream
    // `light2d` pass samples and uses them without an unpack step.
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
    // Fill mixes toward the fill colour and keeps the alpha mask (see
    // sprite.wgsl).
    let fill_linear = sprite_fill_linear(in.fill.rgb, sampled.a);
    let filled = mix(color, fill_linear, in.fill.a);
    // Premultiplied atlases blend `(One, OneMinusSrcAlpha)`, so the tint alpha
    // scales the RGB as well (see sprite.wgsl).
#ifdef PREMULTIPLIED_ALPHA
    let rgb = filled * tint_linear.a;
#else
    let rgb = filled;
#endif
#ifdef FORWARD_LIGHTING
    let lit = evaluate_light_2d(rgb, view_normal, in.world_position);
    return vec4<f32>(lit, sampled.a * tint_linear.a);
#else
    var out: FragmentOutput;
    out.color = vec4<f32>(rgb, sampled.a * tint_linear.a);
    out.normal = vec4<f32>(view_normal, 1.0);
    return out;
#endif
}

@fragment
fn fs_clear() -> FragmentOutput {
    var out: FragmentOutput;
    out.color = vec4<f32>(1.0);
    out.normal = vec4<f32>(1.0);
    return out;
}
