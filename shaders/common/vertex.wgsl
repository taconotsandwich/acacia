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
#ifdef BINDLESS
    // Per-instance material slot into the bindless `binding_array` of albedo
    // textures. Flat-interpolated (an integer index, never blended across the
    // primitive). Present only under BINDLESS so the default layout above is
    // unchanged for every non-bindless pipeline.
    @location(5) @interpolate(flat) material_index: u32,
#endif
};

#ifdef GPU_DRIVEN_INSTANCING
// GPU-driven instancing: the model matrix comes from the per-instance record
// selected through the compacted `visible_indices` list produced by the GPU
// culling pass, not a group-2 `model` uniform. The group-2 `model` binding is
// omitted entirely on this path so the GPU-driven pipeline's group-2 slot is
// empty. `visible_indices[i]` maps the draw's instance index `i` to the
// surviving instance's slot in `instances`.
@group(4) @binding(1)
var<storage, read> visible_indices: array<u32>;
#else
@group(2) @binding(0)
var<uniform> model: mat4x4<f32>;
#endif

@group(4) @binding(0)
var<storage, read> instances: array<InstanceData>;

@vertex
fn vs_main(
    in: VertexInput,
    @builtin(instance_index) instance_index: u32,
) -> VertexOutput {
    var out: VertexOutput;
#ifdef GPU_DRIVEN_INSTANCING
    let inst = visible_indices[instance_index];
    let m = instances[inst].model_matrix;
    let world_pos = m * vec4<f32>(in.position, 1.0);
    out.clip_position = camera.view_proj * world_pos;
    out.world_position = world_pos.xyz;
    out.world_normal = normalize((m * vec4<f32>(in.normal, 0.0)).xyz);
    out.uv = in.uv;
    out.color = in.color;
    out.crossfade_factor = instances[inst].crossfade_factor;
#ifdef BINDLESS
    // Carry this instance's material slot to the fragment stage so it can pick
    // its own albedo from the bindless texture array -- the key to drawing N
    // differently-textured instances in ONE GPU-driven draw.
    out.material_index = instances[inst].material_id;
#endif
    return out;
#else
    let world_pos = model * vec4<f32>(in.position, 1.0);
    out.clip_position = camera.view_proj * world_pos;
    out.world_position = world_pos.xyz;
    out.world_normal = normalize((model * vec4<f32>(in.normal, 0.0)).xyz);
    out.uv = in.uv;
    out.color = in.color;
    out.crossfade_factor = instances[instance_index].crossfade_factor;
#ifdef BINDLESS
    out.material_index = instances[instance_index].material_id;
#endif
    return out;
#endif
}
