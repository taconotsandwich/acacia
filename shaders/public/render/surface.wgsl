// Stable project surface-shader ABI. Names are prefixed so authored shaders
// can import this module without colliding with their own material types.

const ACACIA_SURFACE_ABI_REVISION: u32 = 1u;

struct AcaciaCameraUniforms {
    view: mat4x4<f32>,
    proj: mat4x4<f32>,
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    camera_position: vec3<f32>,
    near: f32,
    far: f32,
    _padding: vec3<f32>,
    inv_exposure: f32,
};

struct AcaciaSurfaceVertexInput {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
    @location(4) tangent: vec4<f32>,
};

struct AcaciaSurfaceVertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) world_position: vec3<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
    @location(4) world_tangent: vec4<f32>,
    @location(5) crossfade_factor: f32,
};

struct AcaciaInstanceData {
    model_matrix: mat4x4<f32>,
    bounds_center: vec3<f32>,
    bounds_radius: f32,
    mesh_id: u32,
    material_id: u32,
    entity_index: u32,
    lod_level: u32,
    crossfade_factor: f32,
    _padding0: f32,
    _padding1: f32,
    _padding2: f32,
};

@group(0) @binding(0)
var<uniform> acacia_camera: AcaciaCameraUniforms;

@group(2) @binding(0)
var<uniform> acacia_model: mat4x4<f32>;

@group(2) @binding(1)
var<storage, read> acacia_instances: array<AcaciaInstanceData>;

fn acacia_transform_tangent(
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

fn acacia_surface_vertex_at(
    input: AcaciaSurfaceVertexInput,
    instance_index: u32,
    object_position: vec3<f32>,
    object_normal: vec3<f32>,
) -> AcaciaSurfaceVertexOutput {
    var output: AcaciaSurfaceVertexOutput;
    let world_position = acacia_model * vec4<f32>(object_position, 1.0);
    output.clip_position = acacia_camera.view_proj * world_position;
    output.world_position = world_position.xyz;
    output.world_normal = normalize((acacia_model * vec4<f32>(object_normal, 0.0)).xyz);
    output.world_tangent = acacia_transform_tangent(
        acacia_model,
        input.tangent,
        output.world_normal,
    );
    output.uv = input.uv;
    output.color = input.color;
    output.crossfade_factor = acacia_instances[instance_index].crossfade_factor;
    return output;
}

fn acacia_surface_vertex(
    input: AcaciaSurfaceVertexInput,
    instance_index: u32,
) -> AcaciaSurfaceVertexOutput {
    return acacia_surface_vertex_at(input, instance_index, input.position, input.normal);
}
