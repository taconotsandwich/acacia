// Sprite render shader.
//
// Vertex slot 0 = shared unit quad (positions in [0, 1], uv in [0, 1]).
// Vertex slot 1 = per-instance SpriteInstance (see src/instance.rs).
//
// Group 0 binding 0 = view uniform (view-projection, colour scale).
// Group 1 binding 0 = atlas texture, binding 1 = atlas sampler (sRGB view).

struct ViewUniform {
    view_projection: mat4x4<f32>,
    // Carries the authored colours into the output's scene-referred light,
    // where its tone map's exposure returns them.
    color_scale: f32,
};

@group(0) @binding(0) var<uniform> view: ViewUniform;
@group(1) @binding(0) var atlas_texture: texture_2d<f32>;
@group(1) @binding(1) var atlas_sampler: sampler;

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
    @location(4) fill: vec4<f32>,
};

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    // Piecewise approximation of the official sRGB-to-linear transform.
    let cutoff = vec3<f32>(0.04045);
    let linear_lo = c / 12.92;
    let linear_hi = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(linear_hi, linear_lo, c <= cutoff);
}

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let cutoff = vec3<f32>(0.0031308);
    let srgb_lo = c * 12.92;
    let srgb_hi = 1.055 * pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(srgb_hi, srgb_lo, c <= cutoff);
}

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    // Apply pivot: shift the quad so the pivot maps to the local origin, then
    // apply the per-instance 2D affine to land in world space.
    let pivoted = in.corner - in.pivot;
    let world_pos = vec2<f32>(
        dot(in.affine_row0, vec3<f32>(pivoted, 1.0)),
        dot(in.affine_row1, vec3<f32>(pivoted, 1.0)),
    );
    let clip = view.view_projection * vec4<f32>(world_pos, 0.0, 1.0);

    // UV: walk from region_min to region_max across the quad. Texture-flip
    // mirrors the UV at quad time (not the world position).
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
    // Invert V: the unit quad's corner.y (== v) is 1 at world-top, but atlas
    // rows are top-left origin (+Y down), so region_min.y is the sprite's top
    // texel. Map world-top -> region_min.y to render right-side-up. This
    // mirrors the tilemap shader's V handling; without it every sprite draws
    // upside down. flip_y still applies by mirroring `v` above.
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
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    // Clamp UVs inside the region (with a half-texel inset) to prevent edge
    // bleed against neighbouring sprites in the atlas. The importer pads
    // each packed sprite with a 1px replicated gutter so the clamp range
    // sits safely inside the visible region.
    let atlas_size = vec2<f32>(textureDimensions(atlas_texture, 0));
    let half_texel = 0.5 / max(atlas_size, vec2<f32>(1.0));
    let uv = clamp(in.uv, in.region_min + half_texel, in.region_max - half_texel);

    // Atlas textures are uploaded as sRGB textures, so textureSample returns
    // linear color. sRGB render targets encode on store; non-sRGB targets need
    // the encode here to preserve authored 2D pixel colors in browser canvases.
    let sampled = textureSample(atlas_texture, atlas_sampler, uv);

    // Tint is sRGB-encoded — decode to linear and multiply.
    let tint_linear = vec4<f32>(srgb_to_linear(in.tint.rgb), in.tint.a);

    let color = sampled.rgb * tint_linear.rgb;
    // Fill replaces the tinted colour by `fill.a` and keeps the texel's alpha
    // mask; tint RGB does not apply to it. A premultiplied atlas stores RGB
    // scaled by coverage, so the fill colour is scaled by the sampled alpha
    // too, in the space the target blends in: encoded on a non-sRGB target,
    // linear otherwise. A full fill then composites exactly the fill colour at
    // the coverage the alpha channel claims.
#ifdef PREMULTIPLIED_ALPHA
#ifdef TARGET_NEEDS_SRGB_ENCODE
    let fill_linear = srgb_to_linear(in.fill.rgb * sampled.a);
#else
    let fill_linear = srgb_to_linear(in.fill.rgb) * sampled.a;
#endif
#else
    let fill_linear = srgb_to_linear(in.fill.rgb);
#endif
    let filled = mix(color, fill_linear, in.fill.a);
#ifdef TARGET_NEEDS_SRGB_ENCODE
    let encoded = linear_to_srgb(filled);
#else
#ifdef SCENE_REFERRED_TARGET
    // A scene-referred target holds linear light, which a tone map resolves.
    let encoded = filled * view.color_scale;
#else
    let encoded = filled;
#endif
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

// A triangle covering the viewport. The fill pipeline blends `(Constant,
// Zero)`, so the pass's blend constant replaces every pixel the camera's
// viewport and scissor admit.
@vertex
fn vs_clear(@builtin(vertex_index) vertex_index: u32) -> @builtin(position) vec4<f32> {
    let uv = vec2<f32>(f32((vertex_index << 1u) & 2u), f32(vertex_index & 2u));
    return vec4<f32>(uv * 2.0 - vec2<f32>(1.0), 0.0, 1.0);
}

@fragment
fn fs_clear() -> @location(0) vec4<f32> {
    return vec4<f32>(1.0);
}
