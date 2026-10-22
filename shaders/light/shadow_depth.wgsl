#import "../common/instance.wgsl"

// light/shadow_depth.wgsl - Depth-only pass for shadow map rendering
//
// Renders geometry from the light's perspective. Only outputs depth,
// no color attachment needed. Used by each CSM cascade pass (atlas/fallback
// path) and by every local (point/spot) shadow tile.

struct LightUniforms {
    light_vp: mat4x4<f32>,
};

@group(0) @binding(0)
var<uniform> light: LightUniforms;

struct ModelUniforms {
    model: mat4x4<f32>,
};

@group(1) @binding(0)
var<uniform> model: ModelUniforms;

#ifdef STORAGE_INSTANCES
@group(1) @binding(1)
var<storage, read> instances: array<InstanceData>;
#endif

@vertex
fn vs_main(@location(0) position: vec3<f32>, @builtin(instance_index) instance_index: u32) -> @builtin(position) vec4<f32> {
#ifdef STORAGE_INSTANCES
    let m = instances[instance_index].model_matrix;
#else
    let m = model.model;
#endif
    return light.light_vp * m * vec4<f32>(position, 1.0);
}
