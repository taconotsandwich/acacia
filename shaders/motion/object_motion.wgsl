// motion/object_motion.wgsl - Writes the motion of the objects that moved,
// over the depth their opaque passes wrote (depth test Equal).
#import "../common/uniforms.wgsl"
#import "../common/motion.wgsl"

// The model binding's buffer: the matrix, then the previous frame's.
struct ModelMotion {
    current: mat4x4<f32>,
    previous: mat4x4<f32>,
};

@group(1) @binding(0)
var<uniform> model: ModelMotion;

struct MotionOutput {
    // Computed as common/vertex.wgsl computes it, so the depth matches.
    @builtin(position) @invariant clip_position: vec4<f32>,
    @location(0) current_clip: vec4<f32>,
    @location(1) previous_clip: vec4<f32>,
};

@vertex
fn vs_main(@location(0) position: vec3<f32>) -> MotionOutput {
    var out: MotionOutput;
    let m = model.current;
    let world_pos = m * vec4<f32>(position, 1.0);
    out.clip_position = camera.view_proj * world_pos;
    out.current_clip = camera.unjittered_view_proj * world_pos;
    out.previous_clip = camera.prev_view_proj * (model.previous * vec4<f32>(position, 1.0));
    return out;
}

@fragment
fn fs_main(in: MotionOutput) -> @location(0) vec4<f32> {
    return vec4<f32>(object_motion(in.current_clip, in.previous_clip), 0.0, 0.0);
}
