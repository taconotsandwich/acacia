// common/motion.wgsl - How far a surface moved on screen since the previous
// frame, as `motion` (acacia_render::motion) stores it: its UV now minus its
// UV then, without either frame's jitter. Binding-free; callers pass the
// camera block they bind.
#import "../public/render/camera.wgsl"

// The smallest normal f16. An object whose motion rounds to zero writes this
// instead, since a zero texel is one no object drew.
const MOTION_NONZERO: f32 = 6.1035156e-5;

fn clip_to_uv(clip: vec4<f32>) -> vec2<f32> {
    let ndc = clip.xy / clip.w;
    return vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
}

fn uv_to_ndc(uv: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
}

// The motion an object writes, from the unjittered clip positions of its
// surface this frame and the frame before.
fn object_motion(current_clip: vec4<f32>, previous_clip: vec4<f32>) -> vec2<f32> {
    var motion = clip_to_uv(current_clip) - clip_to_uv(previous_clip);
    if all(abs(motion) < vec2<f32>(MOTION_NONZERO)) {
        motion.x = MOTION_NONZERO;
    }
    return motion;
}

// The motion the camera alone gives the surface at `uv` and `depth` of the
// jittered frame, from the frame's jittered inverse view-projection, its
// unjittered view-projection, the previous frame's and the camera's
// position. The far plane of a perspective view is the sky, which is
// infinitely far: only the camera's rotation moves it.
fn camera_motion_between(
    inv_view_proj: mat4x4<f32>,
    unjittered_view_proj: mat4x4<f32>,
    prev_view_proj: mat4x4<f32>,
    camera_position: vec3<f32>,
    perspective: bool,
    uv: vec2<f32>,
    depth: f32,
) -> vec2<f32> {
    let world = inv_view_proj * vec4<f32>(uv_to_ndc(uv), depth, 1.0);
    var position = vec4<f32>(world.xyz / world.w, 1.0);
    if depth >= 1.0 && perspective {
        position = vec4<f32>(position.xyz - camera_position, 0.0);
    }
    return clip_to_uv(unjittered_view_proj * position) - clip_to_uv(prev_view_proj * position);
}

// `camera_motion_between` for the view in a camera block.
fn camera_motion(view: AcaciaCameraUniforms, uv: vec2<f32>, depth: f32) -> vec2<f32> {
    return camera_motion_between(
        view.inv_view_proj,
        view.unjittered_view_proj,
        view.prev_view_proj,
        view.camera_position,
        view.proj[2][3] != 0.0,
        uv,
        depth,
    );
}

// The motion at `uv`: what an object wrote there, or else the camera's.
fn scene_motion(
    view: AcaciaCameraUniforms,
    stored: vec2<f32>,
    uv: vec2<f32>,
    depth: f32,
) -> vec2<f32> {
    if view.frame_index == 0u { return vec2<f32>(0.0); }
    if any(stored != vec2<f32>(0.0)) {
        return stored;
    }
    return camera_motion(view, uv, depth);
}
