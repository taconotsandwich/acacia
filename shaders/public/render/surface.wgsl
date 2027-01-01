// Stable project surface-shader ABI. Names are prefixed so authored shaders
// can import this module without colliding with their own material types.

#import "camera.wgsl"

const ACACIA_SURFACE_ABI_REVISION: u32 = 4u;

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
    // The render layers of the object, which acacia_primary_directional_light
    // takes.
    @location(6) @interpolate(flat) layer_mask: u32,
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
    layer_mask: u32,
    _padding2: f32,
    previous_model_matrix: mat4x4<f32>,
};

@group(0) @binding(0)
var<uniform> acacia_camera: AcaciaCameraUniforms;

// The instance table: each draw's record sits at its instance index.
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

fn acacia_billboard_safe_normalize(value: vec3<f32>, fallback: vec3<f32>) -> vec3<f32> {
    let len = length(value);
    if len > 1.1920929e-7 {
        return value / len;
    }
    return fallback;
}

fn acacia_resolve_instance_model_matrix(instance_index: u32) -> mat4x4<f32> {
    let instance = acacia_instances[instance_index];
    let base = instance.model_matrix;
    if (bitcast<u32>(instance._padding2) & 1u) == 0u {
        return base;
    }
    let center = base[3].xyz;
    let scale_x = base[0].x;
    let scale_y = base[1].y;
    let view = acacia_camera.view;
    let minus_forward = vec3<f32>(view[0].z, view[1].z, view[2].z);
    let up_hint = vec3<f32>(view[0].y, view[1].y, view[2].y);
    let normal = acacia_billboard_safe_normalize(
        acacia_camera.camera_position - center,
        acacia_billboard_safe_normalize(minus_forward, vec3<f32>(0.0, 0.0, 1.0)),
    );
    let fallback_up = select(
        vec3<f32>(1.0, 0.0, 0.0),
        vec3<f32>(0.0, 1.0, 0.0),
        abs(normal.y) < 0.95,
    );
    let fallback_right = acacia_billboard_safe_normalize(
        cross(fallback_up, normal),
        vec3<f32>(1.0, 0.0, 0.0),
    );
    let right = acacia_billboard_safe_normalize(cross(up_hint, normal), fallback_right);
    let up = acacia_billboard_safe_normalize(cross(normal, right), vec3<f32>(0.0, 1.0, 0.0));
    return mat4x4<f32>(
        vec4<f32>(right * scale_x, 0.0),
        vec4<f32>(up * scale_y, 0.0),
        vec4<f32>(normal, 0.0),
        vec4<f32>(center, 1.0),
    );
}

fn acacia_surface_vertex_at(
    input: AcaciaSurfaceVertexInput,
    instance_index: u32,
    object_position: vec3<f32>,
    object_normal: vec3<f32>,
) -> AcaciaSurfaceVertexOutput {
    var output: AcaciaSurfaceVertexOutput;
    let model = acacia_resolve_instance_model_matrix(instance_index);
    let world_position = model * vec4<f32>(object_position, 1.0);
    output.clip_position = acacia_camera.view_proj * world_position;
    output.world_position = world_position.xyz;
    output.world_normal = normalize((model * vec4<f32>(object_normal, 0.0)).xyz);
    output.world_tangent = acacia_transform_tangent(
        model,
        input.tangent,
        output.world_normal,
    );
    output.uv = input.uv;
    output.color = input.color;
    output.crossfade_factor = acacia_instances[instance_index].crossfade_factor;
    output.layer_mask = acacia_instances[instance_index].layer_mask;
    return output;
}

fn acacia_surface_vertex(
    input: AcaciaSurfaceVertexInput,
    instance_index: u32,
) -> AcaciaSurfaceVertexOutput {
    return acacia_surface_vertex_at(input, instance_index, input.position, input.normal);
}
