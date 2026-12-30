// common/instance.wgsl - GPU instance data layout matching Rust InstanceData

const INSTANCE_FLAG_BILLBOARD: u32 = 1u;
const INSTANCE_FLAG_NO_RECEIVE_SHADOWS: u32 = 2u;
const INSTANCE_OVERRIDE_SLOT_SHIFT: u32 = 8u;

struct InstanceData {
    model_matrix: mat4x4<f32>,    // offset 0, size 64
    bounds_center: vec3<f32>,      // offset 64, size 12
    bounds_radius: f32,            // offset 76, size 4
    // Context-dependent routing/receiver id:
    // - 0 in resident InstanceTable records (direct draws use instance_index + 1u);
    // - 0-based batch index in InstanceBuffer for gpu_cull.wgsl MULTI_BATCH;
    // - 1-based InstanceTable receiver slot (table_slot + 1u) in compacted
    //   records written by opaque_compact.wgsl.
    mesh_id: u32,                  // offset 80, size 4
    material_id: u32,              // offset 84, size 4
    entity_index: u32,             // offset 88, size 4
    lod_level: u32,                // offset 92, size 4
    crossfade_factor: f32,         // offset 96, size 4
    gi_index: u32,                 // offset 100, size 4
    layer_mask: u32,               // offset 104, size 4
    flags: u32,                    // offset 108, size 4
    previous_model_matrix: mat4x4<f32>, // offset 112, size 64
};
// Total size: 176 bytes

fn billboard_safe_normalize(value: vec3<f32>, fallback: vec3<f32>) -> vec3<f32> {
    let len = length(value);
    if len > 1.1920929e-7 {
        return value / len;
    }
    return fallback;
}

fn billboard_matrix_from_view(
    base: mat4x4<f32>,
    view: mat4x4<f32>,
    camera_position: vec3<f32>,
) -> mat4x4<f32> {
    let center = base[3].xyz;
    let scale_x = base[0].x;
    let scale_y = base[1].y;
    let minus_forward = vec3<f32>(view[0].z, view[1].z, view[2].z);
    let up_hint = vec3<f32>(view[0].y, view[1].y, view[2].y);
    let normal = billboard_safe_normalize(
        camera_position - center,
        billboard_safe_normalize(minus_forward, vec3<f32>(0.0, 0.0, 1.0)),
    );
    let fallback_up = select(
        vec3<f32>(1.0, 0.0, 0.0),
        vec3<f32>(0.0, 1.0, 0.0),
        abs(normal.y) < 0.95,
    );
    let fallback_right = billboard_safe_normalize(
        cross(fallback_up, normal),
        vec3<f32>(1.0, 0.0, 0.0),
    );
    let right = billboard_safe_normalize(cross(up_hint, normal), fallback_right);
    let up = billboard_safe_normalize(cross(normal, right), vec3<f32>(0.0, 1.0, 0.0));
    return mat4x4<f32>(
        vec4<f32>(right * scale_x, 0.0),
        vec4<f32>(up * scale_y, 0.0),
        vec4<f32>(normal, 0.0),
        vec4<f32>(center, 1.0),
    );
}

fn resolve_instance_model_matrix(
    flags: u32,
    base: mat4x4<f32>,
    view: mat4x4<f32>,
    camera_position: vec3<f32>,
) -> mat4x4<f32> {
    if (flags & INSTANCE_FLAG_BILLBOARD) != 0u {
        return billboard_matrix_from_view(base, view, camera_position);
    }
    return base;
}
