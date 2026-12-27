// Sprite render shader.
//
// Vertex slot 0 = shared unit quad (positions in [0, 1], uv in [0, 1]).
// Vertex slot 1 = per-instance SpriteInstance (see src/instance.rs).
//
// Group 0 binding 0 = view uniform (view-projection).
// Group 1 binding 0 = atlas texture (or binding_array under BINDLESS),
//         binding 1 = atlas sampler (or nearest/linear samplers at 1..2 under BINDLESS),
//         binding 3 = per-instance sorted metadata (under BINDLESS).

#ifdef BINDLESS
enable wgpu_binding_array;
#endif

#import "shaders/common/motion.wgsl"
#import "sprite_common.wgsl"

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) tint: vec4<f32>,
    @location(2) region_min: vec2<f32>,
    @location(3) region_max: vec2<f32>,
    @location(4) fill: vec4<f32>,
#ifdef BINDLESS
    @location(5) @interpolate(flat) atlas_index: u32,
    @location(6) @interpolate(flat) alpha_straight: u32,
    @location(7) @interpolate(flat) filter_linear: u32,
#endif
};

fn sprite_vertex(in: VertexInput, instance_index: u32) -> VertexOutput {
    // Apply pivot: shift the quad so the pivot maps to the local origin, then
    // apply the per-instance 2D affine to land in world space.
    let world_pos = sprite_position_snapped(
        in.corner,
        in.pivot,
        in.affine_row0,
        in.affine_row1,
        view.pixel_snap,
    );
    let clip = view.view_projection * vec4<f32>(world_pos, 0.0, 1.0);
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
#ifdef BINDLESS
    let packed_meta = sorted_meta[instance_index];
    out.atlas_index = (in.flags_atlas >> 8u) & 0x00FFFFFFu;
    out.alpha_straight = (packed_meta >> 16u) & 1u;
    out.filter_linear = (packed_meta >> 17u) & 1u;
#else
    let _unused = instance_index;
#endif
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    // Clamp UVs inside the region (with a half-texel inset) to prevent edge
    // bleed against neighbouring sprites in the atlas. The importer pads
    // each packed sprite with a 1px replicated gutter so the clamp range
    // sits safely inside the visible region.
#ifdef BINDLESS
    let sampled = sprite_texel_at(in.atlas_index, in.filter_linear, in.uv, in.region_min, in.region_max);
#else
    let sampled = sprite_texel(in.uv, in.region_min, in.region_max);
#endif

    // Tint is sRGB-encoded — decode to linear and multiply.
    let tint_linear = vec4<f32>(srgb_to_linear(in.tint.rgb), in.tint.a);

    let color = sampled.rgb * tint_linear.rgb;
    // Fill replaces the tinted colour by `fill.a` and keeps the texel's alpha
    // mask; tint RGB does not apply to it.
#ifdef BINDLESS
    let fill_premul = sprite_fill_linear_premul(in.fill.rgb, sampled.a);
    let fill_straight = srgb_to_linear(in.fill.rgb);
    let fill_linear = select(fill_premul, fill_straight, in.alpha_straight != 0u);
#else
    let fill_linear = sprite_fill_linear(in.fill.rgb, sampled.a);
#endif
    let filled = mix(color, fill_linear, in.fill.a);
#ifdef TARGET_NEEDS_SRGB_ENCODE
    let encoded = linear_to_srgb(filled);
#else
    let encoded = filled;
#endif
    // Premultiplied atlases blend `(One, OneMinusSrcAlpha)` and scale RGB by
    // tint alpha. Under BINDLESS the pipeline uses `(One, OneMinusSrcAlpha)`
    // for every sprite and scales straight-alpha RGB by `sampled.a * tint.a`.
#ifdef BINDLESS
    let rgb = select(encoded * tint_linear.a, encoded * (sampled.a * tint_linear.a), in.alpha_straight != 0u);
#else
#ifdef PREMULTIPLIED_ALPHA
    let rgb = encoded * tint_linear.a;
#else
    let rgb = encoded;
#endif
#endif
    return vec4<f32>(rgb, sampled.a * tint_linear.a);
}

@fragment
fn fs_clear() -> @location(0) vec4<f32> {
    return vec4<f32>(1.0);
}

@fragment
fn fs_mask(in: VertexOutput) -> @location(0) vec4<f32> {
#ifdef BINDLESS
    let sampled = sprite_texel_at(in.atlas_index, in.filter_linear, in.uv, in.region_min, in.region_max);
#else
    let sampled = sprite_texel(in.uv, in.region_min, in.region_max);
#endif
    let cutoff = in.tint.r + in.tint.g / 255.0;
    if (sampled.a <= 0.0 || sampled.a < cutoff) {
        discard;
    }
    return vec4<f32>(0.0);
}

@vertex
fn vs_main(in: VertexInput, @builtin(instance_index) instance_index: u32) -> VertexOutput {
    return sprite_vertex(in, instance_index);
}

struct MotionView {
    current: mat4x4<f32>,
    previous: mat4x4<f32>,
    flags: vec4<u32>,
};
@group(2) @binding(0) var<uniform> motion_view: MotionView;

struct MotionVertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) alpha: f32,
    @location(2) region_min: vec2<f32>,
    @location(3) region_max: vec2<f32>,
    @location(4) current_clip: vec4<f32>,
    @location(5) previous_clip: vec4<f32>,
#ifdef BINDLESS
    @location(6) @interpolate(flat) atlas_index: u32,
    @location(7) @interpolate(flat) filter_linear: u32,
#endif
};

@vertex
fn vs_motion(
    in: VertexInput,
    @builtin(instance_index) instance_index: u32,
    @location(9) previous_row0: vec3<f32>,
    @location(10) previous_row1: vec3<f32>,
    @location(11) previous_pivot: vec2<f32>,
) -> MotionVertexOutput {
    let sprite = sprite_vertex(in, instance_index);
    let current = sprite_position(in.corner, in.pivot, in.affine_row0, in.affine_row1);
    let prev_raw = sprite_position(in.corner, previous_pivot, previous_row0, previous_row1);
    let previous = select(current, prev_raw, motion_view.flags.x != 0u);
    var out: MotionVertexOutput;
    out.clip_position = sprite.clip_position;
    out.uv = sprite.uv;
    out.alpha = sprite.tint.a;
    out.region_min = sprite.region_min;
    out.region_max = sprite.region_max;
    out.current_clip = motion_view.current * vec4<f32>(current, 0.0, 1.0);
    out.previous_clip = motion_view.previous * vec4<f32>(previous, 0.0, 1.0);
#ifdef BINDLESS
    out.atlas_index = sprite.atlas_index;
    out.filter_linear = sprite.filter_linear;
#endif
    return out;
}

@fragment
fn fs_motion(in: MotionVertexOutput) -> @location(0) vec4<f32> {
#ifdef BINDLESS
    let sampled = sprite_texel_at(in.atlas_index, in.filter_linear, in.uv, in.region_min, in.region_max);
#else
    let sampled = sprite_texel(in.uv, in.region_min, in.region_max);
#endif
    if (sampled.a * in.alpha <= 0.0) {
        discard;
    }
    // The sprite owns motion at its visible coverage because its depth is
    // tested without replacing the surface behind it.
    return vec4<f32>(object_motion(in.current_clip, in.previous_clip), 0.0, 0.0);
}
