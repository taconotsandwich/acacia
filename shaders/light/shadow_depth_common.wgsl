// light/shadow_depth_common.wgsl - Shared per-instance / per-model transform for depth-only shadow passes
#import "../common/instance.wgsl"

@group(1) @binding(1)
var<storage, read> instances: array<InstanceData>;

fn shadow_model_matrix(instance_index: u32) -> mat4x4<f32> {
    return instances[instance_index].model_matrix;
}
