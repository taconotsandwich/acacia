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
    @location(11) @interpolate(flat) layer_mask: u32,
    @location(12) @interpolate(flat) receiver_slot: u32,
    @location(13) @interpolate(flat) instance_flags: u32,
#ifdef BINDLESS
    // Per-instance material slot into the bindless `binding_array` of albedo
    // textures. Flat-interpolated (an integer index, never blended across the
    // primitive). Present only under BINDLESS so the default layout above is
    // unchanged for every non-bindless pipeline.
    @location(6) @interpolate(flat) material_index: u32,
#else
    // Starting 16-byte block in `object_material_uniforms`, or 0 when the
    // draw reads its shared material uniform buffer directly.
    @location(6) @interpolate(flat) override_slot: u32,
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

// Group 2 is the instance table: every draw reads its model matrix from the
// record at its instance index, and uniform-only built-in material overrides
// from the shared 16-byte-block table at binding 0.
#ifdef BINDLESS
#else
@group(2) @binding(0)
var<storage, read> object_material_uniforms: array<vec4<u32>>;
#endif

@group(2) @binding(1)
var<storage, read> instances: array<InstanceData>;

#ifdef GPU_DRIVEN_INSTANCING
// GPU-driven instancing: the record is selected through the compacted
// `visible_indices` list produced by the GPU culling pass.
// `visible_indices[i]` maps the draw's instance index `i` to the surviving
// instance's slot in `instances`.
@group(2) @binding(2)
var<storage, read> visible_indices: array<u32>;
#endif

fn transform_vertex(
    in: VertexInput,
    instance_index: u32,
) -> VertexOutput {
    var out: VertexOutput;
    out.media_transmittance = vec3<f32>(1.0);
#ifdef GPU_DRIVEN_INSTANCING
    let instance = instances[visible_indices[instance_index]];
#else
    let instance = instances[instance_index];
#endif
    let m = resolve_instance_model_matrix(
        instance.flags,
        instance.model_matrix,
        camera.view,
        camera.camera_position,
    );
    let world_pos = m * vec4<f32>(in.position, 1.0);
    out.clip_position = camera.view_proj * world_pos;
    out.world_position = world_pos.xyz;
    out.world_normal = normalize((m * vec4<f32>(in.normal, 0.0)).xyz);
    out.world_tangent = transform_tangent(m, in.tangent, out.world_normal);
    out.uv = in.uv;
    out.color = in.color;
    out.crossfade_factor = instance.crossfade_factor;
    out.gi_index = instance.gi_index;
    out.layer_mask = instance.layer_mask;
    out.instance_flags = instance.flags;
    // 1-based InstanceTable slot for deferred lighting. Under GPU_DRIVEN_INSTANCING
    // `mesh_id` is a batch index, so the slot comes from `visible_indices`.
    // Otherwise compacted draws carry `table_slot + 1u` in `mesh_id`, while
    // direct InstanceTable draws leave `mesh_id == 0u` and use `instance_index + 1u`.
#ifdef GPU_DRIVEN_INSTANCING
    out.receiver_slot = visible_indices[instance_index] + 1u;
#else
    out.receiver_slot = select(instance_index + 1u, instance.mesh_id, instance.mesh_id != 0u);
#endif
    out.lightmap_uv = in.lightmap_uv;
#ifdef BINDLESS
    // Carry this instance's material slot to the fragment stage so it can pick
    // its own albedo from the bindless texture array -- the key to drawing N
    // differently-textured instances in ONE GPU-driven draw.
    out.material_index = instance.material_id;
#else
    out.override_slot = instance.flags >> INSTANCE_OVERRIDE_SLOT_SHIFT;
#endif
    return out;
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
