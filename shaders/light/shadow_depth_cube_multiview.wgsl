#import "shadow_depth_common.wgsl"

// light/shadow_depth_cube_multiview.wgsl - Depth-only multiview point-cube pass.
//
// One draw is broadcast across the six cube faces of a single point light, each
// face occupying one layer of a windowed `texture_depth_2d_array` view
// ([6*light, 6*light + 6) of the `shadow_point_cubes` cube-array). The pass is
// declared with `set_multiview_window(6*light, 6)`, so `@builtin(view_index)`
// is the 0-based face within the window (the physical layer is `base + view`).
// The six face view-projections for the current light are supplied in a single
// uniform array (group 0); the executing feature binds the per-light sub-range.
// Pair with a pipeline built with `multiview_mask = (1 << 6) - 1`.

const POINT_FACE_COUNT: u32 = 6u;

struct CubeFaceViewProjections {
    face_vp: array<mat4x4<f32>, POINT_FACE_COUNT>,
};

@group(0) @binding(0)
var<uniform> faces: CubeFaceViewProjections;

@vertex
fn vs_main(
    @location(0) position: vec3<f32>,
    @builtin(view_index) view: u32,
    @builtin(instance_index) instance_index: u32,
) -> @builtin(position) vec4<f32> {
    let m = shadow_model_matrix(instance_index);
    return faces.face_vp[view] * m * vec4<f32>(position, 1.0);
}
