// Sprite render shader.
//
// Vertex slot 0 = shared unit quad (positions in [0, 1], uv in [0, 1]).
// Vertex slot 1 = per-instance SpriteInstance (see src/instance.rs).
//
// Group 0 binding 0 = view uniform (view-projection).
// Group 1 binding 0 = atlas texture, binding 1 = atlas sampler (sRGB view).

#import "shaders/common/motion.wgsl"
#import "sprite_common.wgsl"


struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) tint: vec4<f32>,
    @location(2) region_min: vec2<f32>,
    @location(3) region_max: vec2<f32>,
    @location(4) fill: vec4<f32>,
};

fn sprite_vertex(in: VertexInput) -> VertexOutput {
    // Apply pivot: shift the quad so the pivot maps to the local origin, then
    // apply the per-instance 2D affine to land in world space.
    let world_pos = sprite_position(in.corner, in.pivot, in.affine_row0, in.affine_row1);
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
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    // Clamp UVs inside the region (with a half-texel inset) to prevent edge
    // bleed against neighbouring sprites in the atlas. The importer pads
    // each packed sprite with a 1px replicated gutter so the clamp range
    // sits safely inside the visible region.
    let sampled = sprite_texel(in.uv, in.region_min, in.region_max);

    // Tint is sRGB-encoded — decode to linear and multiply.
    let tint_linear = vec4<f32>(srgb_to_linear(in.tint.rgb), in.tint.a);

    let color = sampled.rgb * tint_linear.rgb;
    // Fill replaces the tinted colour by `fill.a` and keeps the texel's alpha
    // mask; tint RGB does not apply to it. A premultiplied atlas stores RGB
    // scaled by coverage, so the fill colour is scaled by the sampled alpha
    // too, in the space the target blends in: encoded on a non-sRGB target,
    // linear otherwise. A full fill then composites exactly the fill colour at
    // the coverage the alpha channel claims.
    let fill_linear = sprite_fill_linear(in.fill.rgb, sampled.a);
    let filled = mix(color, fill_linear, in.fill.a);
#ifdef TARGET_NEEDS_SRGB_ENCODE
    let encoded = linear_to_srgb(filled);
#else
    let encoded = filled;
#endif
    // The pipeline and this variant are chosen per atlas alpha mode. Straight
    // atlases blend `(SrcAlpha, OneMinusSrcAlpha)`, which applies the output
    // alpha to RGB. Premultiplied atlases (RGB premultiplied at import) blend
    // `(One, OneMinusSrcAlpha)`, so the tint alpha must scale RGB here or a
    // faded sprite adds its color to the target instead of fading out. The
    // scale follows the encode: a non-sRGB target blends encoded values, and
    // scaling before the non-linear encode would leave RGB brighter than the
    // coverage the alpha channel claims.
#ifdef PREMULTIPLIED_ALPHA
    let rgb = encoded * tint_linear.a;
#else
    let rgb = encoded;
#endif
    return vec4<f32>(rgb, sampled.a * tint_linear.a);
}

@fragment
fn fs_clear() -> @location(0) vec4<f32> {
    return vec4<f32>(1.0);
}


@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    return sprite_vertex(in);
}

struct MotionView {
    current: mat4x4<f32>,
    previous: mat4x4<f32>,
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
};

@vertex
fn vs_motion(in: VertexInput,
    @location(9) previous_row0: vec3<f32>,
    @location(10) previous_row1: vec3<f32>,
    @location(11) previous_pivot: vec2<f32>,
) -> MotionVertexOutput {
    let sprite = sprite_vertex(in);
    let current = sprite_position(in.corner, in.pivot, in.affine_row0, in.affine_row1);
    let previous = sprite_position(in.corner, previous_pivot, previous_row0, previous_row1);
    var out: MotionVertexOutput;
    out.clip_position = sprite.clip_position;
    out.uv = sprite.uv;
    out.alpha = sprite.tint.a;
    out.region_min = sprite.region_min;
    out.region_max = sprite.region_max;
    out.current_clip = motion_view.current * vec4<f32>(current, 0.0, 1.0);
    out.previous_clip = motion_view.previous * vec4<f32>(previous, 0.0, 1.0);
    return out;
}

@fragment
fn fs_motion(in: MotionVertexOutput) -> @location(0) vec4<f32> {
    if sprite_texel(in.uv, in.region_min, in.region_max).a * in.alpha <= 0.0 {
        discard;
    }
    // The sprite owns motion at its visible coverage because its depth is
    // tested without replacing the surface behind it.
    return vec4<f32>(object_motion(in.current_clip, in.previous_clip), 0.0, 0.0);
}
