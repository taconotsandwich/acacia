#import "ui_common.wgsl"

struct PathVertex {
    position: vec2<f32>,
    center: vec2<f32>,
    color: vec4<f32>,
    radius: f32,
    padding0: f32,
    padding1: f32,
    padding2: f32,
}

@group(0) @binding(0) var<uniform> view: mat4x4<f32>;
@group(0) @binding(1) var<storage, read> vertices: array<PathVertex>;

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) offset: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) radius: f32,
}

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> VertexOutput {
    let vertex = vertices[idx];
    var out: VertexOutput;
    out.clip_position = view * vec4<f32>(vertex.position, 0.0, 1.0);
    out.offset = vertex.position - vertex.center;
    out.color = vec4<f32>(srgb_to_linear(vertex.color.rgb), vertex.color.a);
    out.radius = vertex.radius;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let distance = length(in.offset) - in.radius;
    let direction = in.offset / max(length(in.offset), 0.0001);
    let pixel_width = length(vec2<f32>(dot(direction, dpdx(in.offset)), dot(direction, dpdy(in.offset))));
    let coverage = clamp(0.5 - distance / max(pixel_width, 0.0001), 0.0, 1.0);
    return encode_target(vec4<f32>(in.color.rgb, in.color.a * coverage));
}
