// Line and trail ribbons, expanded from their points for the camera of the
// view being drawn, in the colours they were authored in.

#import "ribbon.wgsl"
#import "../common/view_uniform.wgsl"

struct LineViewUniform {
    projection: ViewUniform,
    camera_position: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> view: LineViewUniform;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32) -> VertexOutput {
    let expanded = ribbon_vertex(vertex_index, view.camera_position.xyz);
    var output: VertexOutput;
    output.position = view.projection.view_projection * vec4<f32>(expanded.position, 1.0);
    output.uv = expanded.uv;
    output.color = expanded.color;
    return output;
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    return input.color;
}
