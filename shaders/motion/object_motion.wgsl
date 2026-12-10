// motion/object_motion.wgsl - Writes the motion of the objects that moved,
// over the depth their opaque passes wrote (depth test Equal).
#import "../common/uniforms.wgsl"
#import "../common/motion.wgsl"
#import "../common/instance.wgsl"

// The instance table: each record holds the matrix, then the previous frame's.
@group(1) @binding(1) var<storage, read> instances: array<InstanceData>;
#ifdef GPU_DRIVEN_INSTANCING
@group(1) @binding(2) var<storage, read> visible_indices: array<u32>;
#endif

struct MotionOutput {
    // Computed as common/vertex.wgsl computes it, so the depth matches.
    @builtin(position) @invariant clip_position: vec4<f32>,
    @location(0) current_clip: vec4<f32>,
    @location(1) previous_clip: vec4<f32>,
    @location(2) @interpolate(flat) moving: u32,
};

@vertex
fn vs_main(
    @location(0) position: vec3<f32>,
#ifdef GPU_DRIVEN_INSTANCING
    @builtin(instance_index) index: u32,
#else
    @builtin(instance_index) index: u32,
    @location(1) previous_position: vec3<f32>,
#endif
) -> MotionOutput {
    var out: MotionOutput;
#ifdef GPU_DRIVEN_INSTANCING
    let instance = instances[visible_indices[index]];
    let raw_m = instance.model_matrix;
    let raw_previous = instance.previous_model_matrix;
    let previous_position = position;
    out.moving = select(0u, 1u, any(raw_m[0] != raw_previous[0]) || any(raw_m[1] != raw_previous[1])
        || any(raw_m[2] != raw_previous[2]) || any(raw_m[3] != raw_previous[3]));
#else
    let instance = instances[index];
    let raw_m = instance.model_matrix;
    let raw_previous = instance.previous_model_matrix;
    // CPU collection selects moving draws; every covered primitive participates,
    // including triangles whose provoking vertex did not deform.
    out.moving = 1u;
#endif
    let m = resolve_instance_model_matrix(
        instance.flags,
        raw_m,
        camera.view,
        camera.camera_position,
    );
    let previous = resolve_instance_model_matrix(
        instance.flags,
        raw_previous,
        camera.view,
        camera.camera_position,
    );
    let world_pos = m * vec4<f32>(position, 1.0);
    out.clip_position = camera.view_proj * world_pos;
    out.current_clip = camera.unjittered_view_proj * world_pos;
    out.previous_clip = camera.prev_view_proj * (previous * vec4<f32>(previous_position, 1.0));
    return out;
}

@fragment
fn fs_main(in: MotionOutput) -> @location(0) vec4<f32> {
    if camera.frame_index == 0u || in.moving == 0u { discard; }
    return vec4<f32>(object_motion(in.current_clip, in.previous_clip), 0.0, 0.0);
}
