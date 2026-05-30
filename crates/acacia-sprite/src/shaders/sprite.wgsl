// Sprite render shader.
//
// Vertex slot 0 = shared unit quad (positions in [0, 1], uv in [0, 1]).
// Vertex slot 1 = per-instance SpriteInstance (see src/instance.rs).
//
// Group 0 binding 0 = view-projection uniform (mat4x4).
// Group 1 binding 0 = atlas texture, binding 1 = atlas sampler (sRGB view).

struct ViewUniform {
    view_projection: mat4x4<f32>,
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
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) tint: vec4<f32>,
    @location(2) region_min: vec2<f32>,
    @location(3) region_max: vec2<f32>,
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

override TARGET_NEEDS_SRGB_ENCODE: f32 = 0.0;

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

    // The pipeline blend state (premultiplied vs straight) is chosen per-
    // atlas at pipeline-build time and handles the final composite. The
    // shader emits straight (un-premultiplied) RGB + alpha; the premultiplied
    // pipeline's blend `(One, OneMinusSrcAlpha)` requires us to pre-multiply
    // here. The straight pipeline's blend `(SrcAlpha, OneMinusSrcAlpha)`
    // handles it without our help.
    //
    // We can't branch at runtime per atlas (one shader handles both pipelines),
    // so we always emit straight RGB + alpha and let the chosen blend state
    // do the right thing. Premultiplied atlases use a `(One, OneMinusSrcAlpha)`
    // blend with sampled.rgb already premultiplied at import time.
    let color = sampled.rgb * tint_linear.rgb;
    let encoded = select(color, linear_to_srgb(color), TARGET_NEEDS_SRGB_ENCODE > 0.5);
    return vec4<f32>(encoded, sampled.a * tint_linear.a);
}
