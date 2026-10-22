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

struct ViewUniform {
    view_projection: mat4x4<f32>,
    color_scale: f32,
};

@group(0) @binding(0) var<uniform> view: ViewUniform;
@group(1) @binding(0) var atlas_texture: texture_2d<f32>;
@group(1) @binding(1) var atlas_sampler: sampler;
@group(2) @binding(0) var normal_texture: texture_2d<f32>;
@group(2) @binding(1) var normal_sampler: sampler;

#ifdef FORWARD_LIGHTING
#import "shaders/light2d/types.wgsl"
@group(3) @binding(0) var<storage, read> light_buffer: LightBuffer2D;
@group(3) @binding(1) var shadow_map_2d: texture_2d<f32>;
#import "shaders/light2d/evaluate.wgsl"
#endif

struct VertexInput {
    // Slot 0: unit quad.
    @location(0) corner: vec2<f32>,
    @location(1) uv: vec2<f32>,
    // Slot 1: per-instance.
    @location(2) affine_row0: vec3<f32>,
    @location(3) affine_row1: vec3<f32>,
    @location(4) region_uv: vec4<f32>,
    @location(5) pivot: vec2<f32>,
    @location(6) color: vec4<f32>,
    @location(7) flags_atlas: u32,
    @location(8) fill: vec4<f32>,
};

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

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    let cutoff = vec3<f32>(0.04045);
    let linear_lo = c / 12.92;
    let linear_hi = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(linear_hi, linear_lo, c <= cutoff);
}

fn safe_normalize(v: vec3<f32>, fallback: vec3<f32>) -> vec3<f32> {
    let len_sq = dot(v, v);
    if (len_sq <= 0.00000001) {
        return fallback;
    }
    return v * inverseSqrt(len_sq);
}


@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    let pivoted = in.corner - in.pivot;
    let world_pos = vec2<f32>(
        dot(in.affine_row0, vec3<f32>(pivoted, 1.0)),
        dot(in.affine_row1, vec3<f32>(pivoted, 1.0)),
    );
    let clip = view.view_projection * vec4<f32>(world_pos, 0.0, 1.0);

    let flip_x = (in.flags_atlas & 1u) != 0u;
    let flip_y = (in.flags_atlas & 2u) != 0u;
    var u = in.uv.x;
    var v = in.uv.y;
    if (flip_x) {
        u = 1.0 - u;
    }
    if (flip_y) {
        v = 1.0 - v;
    }

    let region_min = in.region_uv.xy;
    let region_max = in.region_uv.zw;
    // Invert V to match world-space +Y-up vs atlas +Y-down (see sprite.wgsl).
    // Uses the same atlas convention as sprite.wgsl.
    let uv = vec2<f32>(
        mix(region_min.x, region_max.x, u),
        mix(region_max.y, region_min.y, v),
    );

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
    // Atlas sample (same as the unlit shader).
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
#ifdef PREMULTIPLIED_ALPHA
    let fill_linear = srgb_to_linear(in.fill.rgb) * sampled.a;
#else
    let fill_linear = srgb_to_linear(in.fill.rgb);
#endif
    let filled = mix(color, fill_linear, in.fill.a);
    // Premultiplied atlases blend `(One, OneMinusSrcAlpha)`, so the tint alpha
    // scales the RGB as well (see sprite.wgsl).
#ifdef PREMULTIPLIED_ALPHA
    let rgb = filled * tint_linear.a;
#else
    let rgb = filled;
#endif
#ifdef FORWARD_LIGHTING
    let lit = evaluate_light_2d(rgb, view_normal, in.world_position) * view.color_scale;
    return vec4<f32>(lit, sampled.a * tint_linear.a);
#else
    var out: FragmentOutput;
    out.color = vec4<f32>(rgb, sampled.a * tint_linear.a);
    out.normal = vec4<f32>(view_normal, 1.0);
    return out;
#endif
}

// A triangle covering the viewport; see sprite.wgsl.
@vertex
fn vs_clear(@builtin(vertex_index) vertex_index: u32) -> @builtin(position) vec4<f32> {
    let uv = vec2<f32>(f32((vertex_index << 1u) & 2u), f32(vertex_index & 2u));
    return vec4<f32>(uv * 2.0 - vec2<f32>(1.0), 0.0, 1.0);
}

@fragment
fn fs_clear() -> FragmentOutput {
    var out: FragmentOutput;
    out.color = vec4<f32>(1.0);
    out.normal = vec4<f32>(1.0);
    return out;
}
