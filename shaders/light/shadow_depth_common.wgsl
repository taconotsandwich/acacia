// light/shadow_depth_common.wgsl - Shared per-instance / per-model transform for depth-only shadow passes
#import "../common/instance.wgsl"

struct ModelUniforms {
    model: mat4x4<f32>,
};

@group(1) @binding(0)
var<uniform> model: ModelUniforms;

#ifdef STORAGE_INSTANCES
@group(1) @binding(1)
var<storage, read> instances: array<InstanceData>;
#endif

fn shadow_model_matrix(instance_index: u32) -> mat4x4<f32> {
#ifdef STORAGE_INSTANCES
    return instances[instance_index].model_matrix;
#else
    return model.model;
#endif
}
