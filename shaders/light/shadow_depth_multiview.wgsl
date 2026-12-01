#import "shadow_depth_common.wgsl"

// light/shadow_depth_multiview.wgsl - Depth-only multiview cascade pass.
//
// One draw is broadcast across all directional cascade layers of a
// `texture_depth_2d_array`; `@builtin(view_index)` selects the cascade, and the
// matching cascade view-projection is read from a single uniform array. Pair
// with `set_multiview(cascade_count)` on the pass and a pipeline built with
// `multiview_mask = (1 << cascade_count) - 1`.

const MAX_CASCADES: u32 = 4u;

struct CascadeViewProjections {
    light_vp: array<mat4x4<f32>, MAX_CASCADES>,
};

@group(0) @binding(0)
var<uniform> cascades: CascadeViewProjections;

@vertex
fn vs_main(
    @location(0) position: vec3<f32>,
    @builtin(view_index) view: u32,
    @builtin(instance_index) instance_index: u32,
) -> @builtin(position) vec4<f32> {
    let m = shadow_model_matrix(instance_index);
    return cascades.light_vp[view] * m * vec4<f32>(position, 1.0);
}
