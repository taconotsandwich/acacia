// GPU particle depth-buffer collision.
//
// Runs inside the render graph once the frame's scene depth exists
// (`depth_linear`, NDC depth in an R32Float texture), after the frame's
// simulation steps. One thread per live particle: a particle that sits just
// behind the depth surface under it has crossed that surface this frame and
// collides with it.
//
//   - the surface point is the depth sample unprojected to world space; its
//     normal comes from the neighbouring samples, facing the camera
//   - a particle further behind the surface than it could have travelled
//     this frame (or half its size) is occluded, not touching
//   - the response matches the CPU's (`simulate/collision.rs` `bounce`):
//     v' = v - (1 + bounce) * dot(v, n) * n, scaled by (1 - dampen), the
//     particle placed just outside the surface, and `lifetime_loss` of its
//     lifetime consumed
//   - a collision event is recorded for the effect's sub-emitters
//
// Four storage buffers: particles, alive_indices, indirect_args, events.

#import "particle_common.wgsl"

// Must match `GpuCollisionStep` in `render_gpu/collision.rs`.
struct CollisionStep {
    view_projection: mat4x4<f32>,
    inverse_view_projection: mat4x4<f32>,
    // xyz = camera world position, w = seconds simulated this frame
    camera: vec4<f32>,
    // xyz = emitter world position, w = 1 when particles are stored in its
    // frame
    emitter_position: vec4<f32>,
    emitter_rotation: vec4<f32>,
    // x = bounce, y = dampen, z = lifetime loss
    response: vec4<f32>,
    // x = capacity, y = 1 to bounce, z = 1 to record collision events
    flags: vec4<u32>,
};

@group(0) @binding(0) var<uniform> collision: CollisionStep;
@group(0) @binding(1) var<storage, read_write> particles: array<Particle>;
@group(0) @binding(2) var<storage, read> alive_indices: array<u32>;
@group(0) @binding(3) var<storage, read> indirect_args: array<u32, 5>;
@group(0) @binding(4) var<storage, read_write> events: array<atomic<u32>>;
@group(0) @binding(5) var depth: texture_2d<f32>;

// How far outside the surface a bounced particle is placed
// (`CONTACT_CLEARANCE`).
const CONTACT_CLEARANCE: f32 = 1.0e-3;

fn is_local() -> bool {
    return collision.emitter_position.w > 0.5;
}

fn stored_point_to_world(point: vec3<f32>) -> vec3<f32> {
    if (is_local()) {
        return quat_rotate(collision.emitter_rotation, point) + collision.emitter_position.xyz;
    }
    return point;
}

fn world_point_to_stored(point: vec3<f32>) -> vec3<f32> {
    if (is_local()) {
        return quat_unrotate(collision.emitter_rotation, point - collision.emitter_position.xyz);
    }
    return point;
}

fn stored_vector_to_world(vector: vec3<f32>) -> vec3<f32> {
    if (is_local()) {
        return quat_rotate(collision.emitter_rotation, vector);
    }
    return vector;
}

fn world_vector_to_stored(vector: vec3<f32>) -> vec3<f32> {
    if (is_local()) {
        return quat_unrotate(collision.emitter_rotation, vector);
    }
    return vector;
}

// The world point under `pixel` at NDC depth `ndc_depth`.
fn unproject(pixel: vec2<i32>, size: vec2<f32>, ndc_depth: f32) -> vec3<f32> {
    let uv = (vec2<f32>(pixel) + vec2<f32>(0.5, 0.5)) / size;
    let ndc = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, ndc_depth, 1.0);
    let world = collision.inverse_view_projection * ndc;
    return world.xyz / world.w;
}

// The surface point beside `pixel` along `step`, whichever neighbour lies
// closer to `surface` (the other may sit across a silhouette edge).
fn neighbour(pixel: vec2<i32>, size: vec2<f32>, step: vec2<i32>, surface: vec3<f32>) -> vec3<f32> {
    let limit = vec2<i32>(size) - vec2<i32>(1, 1);
    let ahead_pixel = clamp(pixel + step, vec2<i32>(0, 0), limit);
    let behind_pixel = clamp(pixel - step, vec2<i32>(0, 0), limit);
    let ahead = unproject(ahead_pixel, size, textureLoad(depth, ahead_pixel, 0).x) - surface;
    let behind = surface - unproject(behind_pixel, size, textureLoad(depth, behind_pixel, 0).x);
    if (dot(behind, behind) < dot(ahead, ahead)) {
        return behind;
    }
    return ahead;
}

fn record_collision(position: vec3<f32>, normal: vec3<f32>, seed: u32) {
    let capacity = atomicLoad(&events[EVENT_CAPACITY]);
    let at = atomicAdd(&events[EVENT_COLLISION], 1u);
    if (at >= capacity) {
        return;
    }
    let base = EVENT_BASE + (EVENT_COLLISION * capacity + at) * EVENT_WORDS;
    atomicStore(&events[base], bitcast<u32>(position.x));
    atomicStore(&events[base + 1u], bitcast<u32>(position.y));
    atomicStore(&events[base + 2u], bitcast<u32>(position.z));
    atomicStore(&events[base + 3u], seed);
    atomicStore(&events[base + 4u], bitcast<u32>(normal.x));
    atomicStore(&events[base + 5u], bitcast<u32>(normal.y));
    atomicStore(&events[base + 6u], bitcast<u32>(normal.z));
}

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x;
    if (i >= collision.flags.x || i >= indirect_args[1]) {
        return;
    }
    let slot = alive_indices[i];
    var p = particles[slot];
    if ((p.flags & PARTICLE_ALIVE) == 0u) {
        return;
    }
    let world = stored_point_to_world(p.position);
    let clip = collision.view_projection * vec4<f32>(world, 1.0);
    if (clip.w <= 1.0e-6) {
        return;
    }
    let ndc = clip.xyz / clip.w;
    if (abs(ndc.x) > 1.0 || abs(ndc.y) > 1.0 || ndc.z < 0.0 || ndc.z > 1.0) {
        return;
    }
    let size = vec2<f32>(textureDimensions(depth));
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    let pixel = clamp(
        vec2<i32>(uv * size),
        vec2<i32>(0, 0),
        vec2<i32>(size) - vec2<i32>(1, 1),
    );
    let scene_depth = textureLoad(depth, pixel, 0).x;
    // Nothing drawn there (the far plane), or the particle is in front.
    if (scene_depth >= 1.0 || ndc.z <= scene_depth) {
        return;
    }
    let surface = unproject(pixel, size, scene_depth);
    let camera = collision.camera.xyz;
    let penetration = distance(world, camera) - distance(surface, camera);
    let velocity = stored_vector_to_world(p.velocity);
    let reach = max(length(velocity) * collision.camera.w, p.size * 0.5) + CONTACT_CLEARANCE;
    if (penetration > reach) {
        return;
    }
    let across = neighbour(pixel, size, vec2<i32>(1, 0), surface);
    let down = neighbour(pixel, size, vec2<i32>(0, 1), surface);
    var normal = normalize_or_zero(cross(across, down));
    if (dot(normal, camera - surface) < 0.0) {
        normal = -normal;
    }
    if (collision.flags.z != 0u) {
        record_collision(surface, normal, p.seed);
    }
    if (collision.flags.y == 0u) {
        return;
    }
    let reflected = velocity - normal * ((1.0 + collision.response.x) * dot(velocity, normal));
    let retained = 1.0 - clamp(collision.response.y, 0.0, 1.0);
    p.position = world_point_to_stored(surface + normal * CONTACT_CLEARANCE);
    p.velocity = world_vector_to_stored(reflected * retained);
    let loss = clamp(collision.response.z, 0.0, 1.0);
    if (loss > 0.0) {
        p.age = p.age + loss * p.lifetime;
    }
    particles[slot] = p;
}
