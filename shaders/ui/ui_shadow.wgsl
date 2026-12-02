// ui/ui_shadow.wgsl - Box shadow rendering for UI elements

#import "ui_common.wgsl"

struct UiShadowInstance {
    position: vec2<f32>,
    size: vec2<f32>,
    color: vec4<f32>,
    corner_radius: f32,
    blur_radius: f32,
    inset: f32,
    _padding: f32,
}

@group(0) @binding(0) var<uniform> view: mat4x4<f32>;
@group(0) @binding(1) var<storage, read> instances: array<UiShadowInstance>;

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) size: vec2<f32>,
    @location(3) corner_radius: f32,
    @location(4) blur_radius: f32,
    @location(5) inset: f32,
}

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> VertexOutput {
    let instance_id = idx / 6u;
    let inst = instances[instance_id];
    let corner = quad_corner(idx);
    let world_pos = inst.position + corner * inst.size;
    var out: VertexOutput;
    out.clip_position = view * vec4<f32>(world_pos, 0.0, 1.0);
    out.uv = corner;
    out.color = vec4<f32>(srgb_to_linear(inst.color.rgb), inst.color.a);
    out.size = inst.size;
    out.corner_radius = inst.corner_radius;
    out.blur_radius = inst.blur_radius;
    out.inset = inst.inset;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    // Outset geometry includes blur padding around the spread shape. Measure
    // coverage from that shape, not from the quad's outer edge: otherwise the
    // shadow is still half opaque where rasterization stops. Inset geometry
    // has no outer padding and retains the element's own bounds.
    let padding = select(max(in.blur_radius, 0.0), 0.0, in.inset > 0.5);
    let shape_size = in.size - vec2<f32>(2.0 * padding);
    if any(shape_size <= vec2<f32>(0.0)) {
        return vec4<f32>(0.0);
    }
    let point = in.uv * in.size - vec2<f32>(padding);
    let d = sdf_rounded_rect(point, shape_size, vec4<f32>(in.corner_radius));

    // sigma controls the blur falloff; when blur_radius is 0 use sharp edge
    let sigma = max(
        select(fwidth(d), in.blur_radius * 0.5, in.blur_radius > 0.0),
        0.0001,
    );

    // Outset: opaque inside SDF, fading out. Inset: transparent inside, opaque outside.
    let outset_alpha = 1.0 - smoothstep(-sigma, sigma, d);
    let inset_alpha = smoothstep(-sigma, sigma, d);
    let alpha = select(outset_alpha, inset_alpha, in.inset > 0.5);

    return encode_target(vec4<f32>(in.color.rgb, in.color.a * alpha));
}
