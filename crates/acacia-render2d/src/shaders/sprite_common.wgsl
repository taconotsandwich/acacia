// Shared declarations and helpers for sprite.wgsl and sprite_lit.wgsl.
#import "shaders/common/color.wgsl"
#import "shaders/common/fullscreen.wgsl"

struct SpriteViewUniform {
    view_projection: mat4x4<f32>,
    pixel_snap: vec4<f32>,
};

@group(0) @binding(0) var<uniform> view: SpriteViewUniform;
#ifdef BINDLESS
@group(1) @binding(0) var atlas_textures: binding_array<texture_2d<f32>>;
@group(1) @binding(1) var atlas_nearest_sampler: sampler;
@group(1) @binding(2) var atlas_linear_sampler: sampler;
@group(1) @binding(3) var<storage, read> sorted_meta: array<u32>;
#else
@group(1) @binding(0) var atlas_texture: texture_2d<f32>;
@group(1) @binding(1) var atlas_sampler: sampler;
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

fn sprite_position(corner: vec2<f32>, pivot: vec2<f32>, row0: vec3<f32>, row1: vec3<f32>) -> vec2<f32> {
    let local = vec3<f32>(corner - pivot, 1.0);
    return vec2<f32>(dot(row0, local), dot(row1, local));
}

fn sprite_snap_edge(raw_edge: vec2<f32>, step: vec2<f32>, bias: vec2<f32>) -> vec2<f32> {
    let texels = raw_edge / step;
    var snapped = floor(texels + bias);
    if (snapped.x == 0.0 && snapped.y == 0.0 && (texels.x != 0.0 || texels.y != 0.0)) {
        if (abs(texels.x) >= abs(texels.y)) {
            snapped.x = select(-1.0, 1.0, texels.x >= 0.0);
        } else {
            snapped.y = select(-1.0, 1.0, texels.y >= 0.0);
        }
    }
    return snapped * step;
}

fn sprite_position_snapped(
    corner: vec2<f32>,
    pivot: vec2<f32>,
    row0: vec3<f32>,
    row1: vec3<f32>,
    pixel_snap: vec4<f32>,
) -> vec2<f32> {
    if (pixel_snap.z > 0.0 && pixel_snap.w > 0.0) {
        let origin = pixel_snap.xy;
        let step = pixel_snap.zw;
        let bias = vec2<f32>(0.5 + (1.0 / 64.0));
        let p00 = sprite_position(vec2<f32>(0.0, 0.0), pivot, row0, row1);
        let snapped_p00 = origin + floor((p00 - origin) / step + bias) * step;
        let dx = sprite_snap_edge(vec2<f32>(row0.x, row1.x), step, bias);
        let dy = sprite_snap_edge(vec2<f32>(row0.y, row1.y), step, bias);
        return snapped_p00 + dx * corner.x + dy * corner.y;
    }
    return sprite_position(corner, pivot, row0, row1);
}

fn sprite_flip_uv(uv_in: vec2<f32>, region_min: vec2<f32>, region_max: vec2<f32>, flags_atlas: u32) -> vec2<f32> {
    let flip_x = (flags_atlas & 1u) != 0u;
    let flip_y = (flags_atlas & 2u) != 0u;
    let u = select(uv_in.x, 1.0 - uv_in.x, flip_x);
    let v = select(uv_in.y, 1.0 - uv_in.y, flip_y);
    // Invert V: the unit quad's corner.y (== v) is 1 at world-top, but atlas
    // rows are top-left origin (+Y down), so region_min.y is the sprite's top
    // texel. Map world-top -> region_min.y to render right-side-up.
    return vec2<f32>(
        mix(region_min.x, region_max.x, u),
        mix(region_max.y, region_min.y, v),
    );
}

#ifdef BINDLESS
fn sprite_texel_at(
    atlas_index: u32,
    filter_linear: u32,
    coords: vec2<f32>,
    region_min: vec2<f32>,
    region_max: vec2<f32>,
) -> vec4<f32> {
    let atlas_size = vec2<f32>(textureDimensions(atlas_textures[atlas_index], 0));
    let half_texel = 0.5 / max(atlas_size, vec2<f32>(1.0));
    let uv = clamp(coords, region_min + half_texel, region_max - half_texel);
    let ddx = dpdx(uv);
    let ddy = dpdy(uv);
    if (filter_linear != 0u) {
        return textureSampleGrad(atlas_textures[atlas_index], atlas_linear_sampler, uv, ddx, ddy);
    }
    return textureSampleGrad(atlas_textures[atlas_index], atlas_nearest_sampler, uv, ddx, ddy);
}

fn sprite_fill_linear_premul(fill_rgb: vec3<f32>, sampled_alpha: f32) -> vec3<f32> {
#ifdef TARGET_NEEDS_SRGB_ENCODE
    return srgb_to_linear(fill_rgb * sampled_alpha);
#else
    return srgb_to_linear(fill_rgb) * sampled_alpha;
#endif
}
#else
fn sprite_texel(coords: vec2<f32>, region_min: vec2<f32>, region_max: vec2<f32>) -> vec4<f32> {
    let atlas_size = vec2<f32>(textureDimensions(atlas_texture, 0));
    let half_texel = 0.5 / max(atlas_size, vec2<f32>(1.0));
    let uv = clamp(coords, region_min + half_texel, region_max - half_texel);
    return textureSample(atlas_texture, atlas_sampler, uv);
}

fn sprite_fill_linear(fill_rgb: vec3<f32>, sampled_alpha: f32) -> vec3<f32> {
#ifdef PREMULTIPLIED_ALPHA
#ifdef TARGET_NEEDS_SRGB_ENCODE
    return srgb_to_linear(fill_rgb * sampled_alpha);
#else
    return srgb_to_linear(fill_rgb) * sampled_alpha;
#endif
#else
    return srgb_to_linear(fill_rgb);
#endif
}
#endif

@vertex
fn vs_clear(@builtin(vertex_index) vertex_index: u32) -> @builtin(position) vec4<f32> {
    return fullscreen_position(vertex_index, 0.0);
}
