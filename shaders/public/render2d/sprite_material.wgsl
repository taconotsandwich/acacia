// Public 2D sprite material-shader ABI (`@acacia/render2d/sprite_material.wgsl`).
// Names are prefixed so authored sprite shaders can import this module without
// colliding with their own `@group(2)` material uniforms, textures, or helpers.

const ACACIA_SPRITE_ABI_REVISION: u32 = 1u;
const ACACIA_SPRITE_FLAG_FLIP_X: u32 = 1u;
const ACACIA_SPRITE_FLAG_FLIP_Y: u32 = 2u;
const ACACIA_SPRITE_FLAG_ALPHA_STRAIGHT: u32 = 4u;
const ACACIA_SPRITE_FLAG_TARGET_SRGB_ENCODE: u32 = 8u;

struct AcaciaSpriteViewUniform {
    view_projection: mat4x4<f32>,
    pixel_snap: vec4<f32>,
};

struct AcaciaSpriteVertexInput {
    // Slot 0: unit quad or polygon sprite mesh.
    @location(0) corner: vec2<f32>,
    @location(1) uv: vec2<f32>,
    // Slot 1: per-instance SpriteInstance.
    @location(2) affine_row0: vec3<f32>,
    @location(3) affine_row1: vec3<f32>,
    @location(4) region_uv: vec4<f32>,
    @location(5) pivot: vec2<f32>,
    @location(6) color: vec4<f32>,
    @location(7) flags_atlas: u32,
    @location(8) fill: vec4<f32>,
};

struct AcaciaSpriteVertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) local_uv: vec2<f32>,
    @location(2) world_position: vec2<f32>,
    @location(3) tint: vec4<f32>,
    @location(4) region_min: vec2<f32>,
    @location(5) region_max: vec2<f32>,
    @location(6) fill: vec4<f32>,
    // Bits 0 to 7 are the ACACIA_SPRITE_FLAG values, and bits 24 to 31 the
    // sprite's sort layer, which the engine writes for the 2D lights.
    @location(7) @interpolate(flat) flags: u32,
};

@group(0) @binding(0)
var<uniform> acacia_sprite_view: AcaciaSpriteViewUniform;

@group(1) @binding(0)
var acacia_sprite_texture: texture_2d<f32>;

@group(1) @binding(1)
var acacia_sprite_sampler: sampler;

fn acacia_sprite_position(corner: vec2<f32>, pivot: vec2<f32>, row0: vec3<f32>, row1: vec3<f32>) -> vec2<f32> {
    let local = vec3<f32>(corner - pivot, 1.0);
    return vec2<f32>(dot(row0, local), dot(row1, local));
}

fn acacia_sprite_snap_edge(raw_edge: vec2<f32>, step: vec2<f32>, bias: vec2<f32>) -> vec2<f32> {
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

fn acacia_sprite_world_position(input: AcaciaSpriteVertexInput) -> vec2<f32> {
    let pixel_snap = acacia_sprite_view.pixel_snap;
    if (pixel_snap.z > 0.0 && pixel_snap.w > 0.0) {
        let origin = pixel_snap.xy;
        let step = pixel_snap.zw;
        let bias = vec2<f32>(0.5 + (1.0 / 64.0));
        let p00 = acacia_sprite_position(vec2<f32>(0.0, 0.0), input.pivot, input.affine_row0, input.affine_row1);
        let snapped_p00 = origin + floor((p00 - origin) / step + bias) * step;
        let dx = acacia_sprite_snap_edge(vec2<f32>(input.affine_row0.x, input.affine_row1.x), step, bias);
        let dy = acacia_sprite_snap_edge(vec2<f32>(input.affine_row0.y, input.affine_row1.y), step, bias);
        return snapped_p00 + dx * input.corner.x + dy * input.corner.y;
    }
    return acacia_sprite_position(input.corner, input.pivot, input.affine_row0, input.affine_row1);
}

fn acacia_sprite_vertex(input: AcaciaSpriteVertexInput) -> AcaciaSpriteVertexOutput {
    let world_position = acacia_sprite_world_position(input);
    let region_min = input.region_uv.xy;
    let region_max = input.region_uv.zw;
    let flip_x = (input.flags_atlas & ACACIA_SPRITE_FLAG_FLIP_X) != 0u;
    let flip_y = (input.flags_atlas & ACACIA_SPRITE_FLAG_FLIP_Y) != 0u;
    let u = select(input.uv.x, 1.0 - input.uv.x, flip_x);
    let v = select(input.uv.y, 1.0 - input.uv.y, flip_y);
    let local_uv = vec2<f32>(u, 1.0 - v);

    var out: AcaciaSpriteVertexOutput;
    out.clip_position = acacia_sprite_view.view_projection * vec4<f32>(world_position, 0.0, 1.0);
    out.uv = mix(region_min, region_max, local_uv);
    out.local_uv = local_uv;
    out.world_position = world_position;
    out.tint = input.color;
    out.region_min = region_min;
    out.region_max = region_max;
    out.fill = input.fill;
    out.flags = input.flags_atlas & 0xFF0000FFu;
    return out;
}

fn acacia_sprite_linear_to_srgb(color: vec3<f32>) -> vec3<f32> {
    let clamped = max(color, vec3<f32>(0.0));
    let cutoff = vec3<f32>(0.0031308);
    let lo = clamped * 12.92;
    let hi = 1.055 * pow(clamped, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, clamped <= cutoff);
}

fn acacia_sprite_srgb_to_linear(color: vec3<f32>) -> vec3<f32> {
    let clamped = max(color, vec3<f32>(0.0));
    let cutoff = vec3<f32>(0.04045);
    let lo = clamped / 12.92;
    let hi = pow((clamped + 0.055) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, clamped <= cutoff);
}

// Size of one atlas texel in normalized UV coordinates.
fn acacia_sprite_texel_size() -> vec2<f32> {
    let atlas_size = vec2<f32>(textureDimensions(acacia_sprite_texture, 0));
    return 1.0 / max(atlas_size, vec2<f32>(1.0));
}

// Sample the sprite atlas clamped inside the sprite's region with a half-texel inset.
fn acacia_sprite_sample(input: AcaciaSpriteVertexOutput, uv: vec2<f32>) -> vec4<f32> {
    let half_texel = 0.5 * acacia_sprite_texel_size();
    let inset = min(half_texel, max((input.region_max - input.region_min) * 0.5, vec2<f32>(0.0)));
    let clamped = clamp(uv, input.region_min + inset, input.region_max - inset);
    return textureSampleLevel(acacia_sprite_texture, acacia_sprite_sampler, clamped, 0.0);
}

// Sample the sprite atlas only when `uv` lies inside the sprite's region,
// returning transparent black outside so atlas neighbours never bleed into outlines.
fn acacia_sprite_sample_in_bounds(input: AcaciaSpriteVertexOutput, uv: vec2<f32>) -> vec4<f32> {
    if (uv.x < input.region_min.x || uv.x > input.region_max.x
        || uv.y < input.region_min.y || uv.y > input.region_max.y)
    {
        return vec4<f32>(0.0);
    }
    return acacia_sprite_sample(input, uv);
}

// Sample the sprite atlas as straight linear RGBA regardless of whether the
// atlas stores straight or premultiplied RGB.
fn acacia_sprite_sample_straight(input: AcaciaSpriteVertexOutput, uv: vec2<f32>) -> vec4<f32> {
    let sampled = acacia_sprite_sample(input, uv);
    if ((input.flags & ACACIA_SPRITE_FLAG_ALPHA_STRAIGHT) != 0u) {
        return sampled;
    }
    if (sampled.a <= 0.0001) {
        return vec4<f32>(0.0);
    }
    return vec4<f32>(clamp(sampled.rgb / sampled.a, vec3<f32>(0.0), vec3<f32>(1.0)), sampled.a);
}

// Decode the sprite's sRGB tint into linear RGB with straight alpha.
fn acacia_sprite_tint_linear(input: AcaciaSpriteVertexOutput) -> vec4<f32> {
    return vec4<f32>(acacia_sprite_srgb_to_linear(input.tint.rgb), input.tint.a);
}

// Encode straight linear RGBA for the sprite target (applying sRGB encoding
// when drawing into a non-sRGB display target).
fn acacia_sprite_output(input: AcaciaSpriteVertexOutput, color: vec4<f32>) -> vec4<f32> {
    let alpha = clamp(color.a, 0.0, 1.0);
    var rgb = max(color.rgb, vec3<f32>(0.0));
    if ((input.flags & ACACIA_SPRITE_FLAG_TARGET_SRGB_ENCODE) != 0u) {
        rgb = acacia_sprite_linear_to_srgb(min(rgb, vec3<f32>(1.0)));
    }
    return vec4<f32>(rgb, alpha);
}

// Encode straight linear RGBA into premultiplied target-encoded RGBA for
// passes using `blend = "premultiplied"`.
fn acacia_sprite_output_premultiplied(input: AcaciaSpriteVertexOutput, color: vec4<f32>) -> vec4<f32> {
    let encoded = acacia_sprite_output(input, color);
    return vec4<f32>(encoded.rgb * encoded.a, encoded.a);
}
