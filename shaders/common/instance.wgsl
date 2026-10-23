// common/instance.wgsl - GPU instance data layout matching Rust InstanceData

struct InstanceData {
    model_matrix: mat4x4<f32>,    // offset 0, size 64
    bounds_center: vec3<f32>,      // offset 64, size 12
    bounds_radius: f32,            // offset 76, size 4
    mesh_id: u32,                  // offset 80, size 4
    material_id: u32,              // offset 84, size 4
    entity_index: u32,             // offset 88, size 4
    lod_level: u32,                // offset 92, size 4
    crossfade_factor: f32,         // offset 96, size 4
    _padding0: f32,                // offset 100, size 4
    _padding1: f32,                // offset 104, size 4
    _padding2: f32,                // offset 108, size 4
    previous_model_matrix: mat4x4<f32>, // offset 112, size 64
};
// Total size: 176 bytes
