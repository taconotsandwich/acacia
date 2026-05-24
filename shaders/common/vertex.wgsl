// common/vertex.wgsl - Standard vertex input/output and vertex shader
#import "uniforms.wgsl"
#import "instance.wgsl"

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) normal:   vec3<f32>,
    @location(2) uv:       vec2<f32>,
    @location(3) color:    vec4<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) world_position:   vec3<f32>,
    @location(1) world_normal:     vec3<f32>,
    @location(2) uv:               vec2<f32>,
    @location(3) color:            vec4<f32>,
    @location(4) crossfade_factor: f32,
};

@group(2) @binding(0)
var<uniform> model: mat4x4<f32>;

@group(4) @binding(0)
var<storage, read> instances: array<InstanceData>;

@vertex
fn vs_main(
    in: VertexInput,
    @builtin(instance_index) instance_index: u32,
) -> VertexOutput {
    var out: VertexOutput;
    let world_pos = model * vec4<f32>(in.position, 1.0);
    out.clip_position = camera.view_proj * world_pos;
    out.world_position = world_pos.xyz;
    out.world_normal = normalize((model * vec4<f32>(in.normal, 0.0)).xyz);
    out.uv = in.uv;
    out.color = in.color;
    out.crossfade_factor = instances[instance_index].crossfade_factor;
    return out;
}
