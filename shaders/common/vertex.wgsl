// common/vertex.wgsl - Standard vertex input/output and vertex shader
#import "uniforms.wgsl"
#import "instance.wgsl"
#import "vertex_media.wgsl"

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) normal:   vec3<f32>,
    @location(2) uv:       vec2<f32>,
    @location(3) color:    vec4<f32>,
    @location(4) tangent:  vec4<f32>,
    @location(5) lightmap_uv: vec2<f32>,
};

struct VertexOutput {
    // Invariant, so every pass drawing a mesh puts it at the same depth: the
    // forward-opaque and object-motion passes test against the opaque depth.
    @builtin(position) @invariant clip_position: vec4<f32>,
    @location(0) world_position:   vec3<f32>,
    @location(1) world_normal:     vec3<f32>,
    @location(2) uv:               vec2<f32>,
    @location(3) color:            vec4<f32>,
    @location(4) world_tangent:    vec4<f32>,
    @location(5) crossfade_factor: f32,
    @location(7) media_luminance: vec3<f32>,
    @location(8) media_transmittance: vec3<f32>,
    @location(9) lightmap_uv: vec2<f32>,
    @location(10) @interpolate(flat) gi_index: u32,
#ifdef BINDLESS
    // Per-instance material slot into the bindless `binding_array` of albedo
    // textures. Flat-interpolated (an integer index, never blended across the
    // primitive). Present only under BINDLESS so the default layout above is
    // unchanged for every non-bindless pipeline.
    @location(6) @interpolate(flat) material_index: u32,
#endif
};

fn transform_tangent(
    model_matrix: mat4x4<f32>,
    tangent: vec4<f32>,
    world_normal: vec3<f32>,
) -> vec4<f32> {
    let transformed = (model_matrix * vec4<f32>(tangent.xyz, 0.0)).xyz;
    let orthogonal = transformed - world_normal * dot(world_normal, transformed);
    let world_tangent = normalize(orthogonal);
    let linear = mat3x3<f32>(
        model_matrix[0].xyz,
        model_matrix[1].xyz,
        model_matrix[2].xyz,
    );
    let mirror_sign = select(-1.0, 1.0, determinant(linear) >= 0.0);
    return vec4<f32>(world_tangent, tangent.w * mirror_sign);
}

#ifdef GPU_DRIVEN_INSTANCING
// GPU-driven instancing: the model matrix comes from the per-instance record
// selected through the compacted `visible_indices` list produced by the GPU
// culling pass, not a group-2 `model` uniform. The group-2 `model` binding is
// omitted on this path; group 2 holds instances and visible indices. `visible_indices[i]` maps the draw's instance index `i` to the
// surviving instance's slot in `instances`.
@group(2) @binding(2)
var<storage, read> visible_indices: array<u32>;
#else
@group(2) @binding(0)
var<uniform> model: mat4x4<f32>;
#endif

@group(2) @binding(1)
var<storage, read> instances: array<InstanceData>;

fn transform_vertex(
    in: VertexInput,
    instance_index: u32,
) -> VertexOutput {
    var out: VertexOutput;
    out.media_transmittance = vec3<f32>(1.0);
#ifdef GPU_DRIVEN_INSTANCING
    let inst = visible_indices[instance_index];
    let m = instances[inst].model_matrix;
    let world_pos = m * vec4<f32>(in.position, 1.0);
    out.clip_position = camera.view_proj * world_pos;
    out.world_position = world_pos.xyz;
    out.world_normal = normalize((m * vec4<f32>(in.normal, 0.0)).xyz);
    out.world_tangent = transform_tangent(m, in.tangent, out.world_normal);
    out.uv = in.uv;
    out.color = in.color;
    out.crossfade_factor = instances[inst].crossfade_factor;
    out.gi_index = instances[inst].gi_index;
    out.lightmap_uv = in.lightmap_uv;
#ifdef BINDLESS
    // Carry this instance's material slot to the fragment stage so it can pick
    // its own albedo from the bindless texture array -- the key to drawing N
    // differently-textured instances in ONE GPU-driven draw.
    out.material_index = instances[inst].material_id;
#endif
    return out;
#else
#ifdef STORAGE_INSTANCES
    let m = instances[instance_index].model_matrix;
#else
    let m = model;
#endif
    let world_pos = m * vec4<f32>(in.position, 1.0);
    out.clip_position = camera.view_proj * world_pos;
    out.world_position = world_pos.xyz;
    out.world_normal = normalize((m * vec4<f32>(in.normal, 0.0)).xyz);
    out.world_tangent = transform_tangent(m, in.tangent, out.world_normal);
    out.uv = in.uv;
    out.color = in.color;
    out.crossfade_factor = instances[instance_index].crossfade_factor;
    out.gi_index = instances[instance_index].gi_index;
    out.lightmap_uv = in.lightmap_uv;
#ifdef BINDLESS
    out.material_index = instances[instance_index].material_id;
#endif
    return out;
#endif
}

@vertex fn vs_main(in: VertexInput, @builtin(instance_index) index: u32) -> VertexOutput {
    return transform_vertex(in, index);
}

@vertex fn vs_media(in: VertexInput, @builtin(instance_index) index: u32) -> VertexOutput {
    var out = transform_vertex(in, index);
    let media = vertex_transport(out.clip_position, out.world_position);
    out.media_luminance = media.luminance;
    out.media_transmittance = media.transmittance;
    return out;
}

fn apply_vertex_media(in: VertexOutput, color: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(color.rgb * in.media_transmittance + in.media_luminance, color.a);
}
