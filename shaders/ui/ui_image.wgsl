// ui/ui_image.wgsl - RGBA image rendering for UI background images

struct UiImageInstance {
    position: vec2<f32>,
    size: vec2<f32>,
    uv_min: vec2<f32>,
    uv_max: vec2<f32>,
    color: vec4<f32>,
    tile_origin: vec2<f32>,
    tile_size: vec2<f32>,
    tile_spacing: vec2<f32>,
    repeat_mode: vec2<u32>,
}

@group(0) @binding(0) var<uniform> view: mat4x4<f32>;
@group(0) @binding(1) var<storage, read> instances: array<UiImageInstance>;
@group(1) @binding(0) var image_texture: texture_2d<f32>;
@group(1) @binding(1) var image_sampler: sampler;

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let cutoff = vec3<f32>(0.0031308);
    let srgb_lo = c * 12.92;
    let srgb_hi = 1.055 * pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(srgb_hi, srgb_lo, c <= cutoff);
}

fn encode_target(color: vec4<f32>) -> vec4<f32> {
#ifdef TARGET_NEEDS_SRGB_ENCODE
    return vec4<f32>(
        linear_to_srgb(color.rgb),
        color.a,
    );
#else
    return color;
#endif
}

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) local_position: vec2<f32>,
    @location(1) @interpolate(flat) instance_id: u32,
}

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> VertexOutput {
    let instance_id = idx / 6u;
    let vertex_id = idx % 6u;
    let inst = instances[instance_id];

    var corner: vec2<f32>;
    switch vertex_id {
        case 0u: { corner = vec2<f32>(0.0, 0.0); }
        case 1u: { corner = vec2<f32>(1.0, 0.0); }
        case 2u: { corner = vec2<f32>(0.0, 1.0); }
        case 3u: { corner = vec2<f32>(1.0, 0.0); }
        case 4u: { corner = vec2<f32>(1.0, 1.0); }
        default: { corner = vec2<f32>(0.0, 1.0); }
    }

    let world_pos = inst.position + corner * inst.size;
    var out: VertexOutput;
    out.clip_position = view * vec4<f32>(world_pos, 0.0, 1.0);
    out.local_position = corner * inst.size;
    out.instance_id = instance_id;
    return out;
}

fn tile_coordinate(
    coordinate: f32,
    origin: f32,
    size: f32,
    spacing: f32,
    repeat_mode: u32,
) -> f32 {
    if size <= 0.0 {
        return -1.0;
    }
    if repeat_mode == 0u {
        if coordinate < origin || coordinate >= origin + size {
            return -1.0;
        }
        return (coordinate - origin) / size;
    }

    let stride = size + spacing;
    if stride <= 0.0 {
        return -1.0;
    }
    let relative = coordinate - origin;
    let within_stride = relative - floor(relative / stride) * stride;
    if within_stride >= size {
        return -1.0;
    }
    return within_stride / size;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let inst = instances[in.instance_id];
    let tile_uv = vec2<f32>(
        tile_coordinate(
            in.local_position.x,
            inst.tile_origin.x,
            inst.tile_size.x,
            inst.tile_spacing.x,
            inst.repeat_mode.x,
        ),
        tile_coordinate(
            in.local_position.y,
            inst.tile_origin.y,
            inst.tile_size.y,
            inst.tile_spacing.y,
            inst.repeat_mode.y,
        ),
    );
    if tile_uv.x < 0.0 || tile_uv.y < 0.0 {
        discard;
    }
    let uv = mix(inst.uv_min, inst.uv_max, tile_uv);
    let tex_color = textureSample(image_texture, image_sampler, uv);
    return encode_target(tex_color * inst.color);
}
