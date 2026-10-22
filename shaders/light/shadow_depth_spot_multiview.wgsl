#import "../common/instance.wgsl"

// light/shadow_depth_spot_multiview.wgsl - Depth-only multiview spot pass.
//
// One draw is broadcast across a contiguous window of spot shadow layers in the
// `shadow_spot_array` `texture_depth_2d_array`. The pass is declared with
// `set_multiview_window(base_layer, view_count)`, so `@builtin(view_index)` is
// the 0-based spot within the window (the physical layer is `base + view`) and
// up to `SPOT_VIEW_COUNT` spots render in one pass. Each spot's view-projection
// for the current window is supplied in a single uniform array (group 0); the
// executing feature binds the per-window sub-range. Pair with a pipeline built
// with `multiview_mask = (1 << SPOT_VIEW_COUNT) - 1`.

const SPOT_VIEW_COUNT: u32 = 8u;

struct SpotViewProjections {
    spot_vp: array<mat4x4<f32>, SPOT_VIEW_COUNT>,
};

@group(0) @binding(0)
var<uniform> spots: SpotViewProjections;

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
fn vs_main(
    @location(0) position: vec3<f32>,
    @builtin(view_index) view: u32,
    @builtin(instance_index) instance_index: u32,
) -> @builtin(position) vec4<f32> {
#ifdef STORAGE_INSTANCES
    let m = instances[instance_index].model_matrix;
#else
    let m = model.model;
#endif
    return spots.spot_vp[view] * m * vec4<f32>(position, 1.0);
}
