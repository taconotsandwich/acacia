// GPU particle billboard shader (Phase 2, vertex-pull indirect draw).
//
// The GPU analogue of `billboard.wgsl`. Instead of a per-instance vertex buffer
// (`ParticleInstance3D` at slot 1), this shader *pulls* each instance's particle
// straight out of the GPU-simulated storage buffers the compute pipeline already
// produced this frame:
//
//   * `@builtin(instance_index)` runs `0 .. instance_count`, where
//     `instance_count` comes from the GPU-written `indirect_args` buffer (the
//     compacted alive count) via `draw_indexed_indirect` — the CPU never reads
//     it back.
//   * `particles[alive_indices[instance_index]]` selects the live particle for
//     this instance: `alive_indices` is the compacted slot list the compact
//     kernel wrote (instance N -> alive_indices[N] -> particles[slot]).
//
// The camera-facing quad expansion + the `ViewUniform` struct are copied
// VERBATIM from `billboard.wgsl` so CPU and GPU billboards share ONE camera
// basis (the same `VfxViewBuffer` is bound at `@group(0)`), guaranteeing the two
// backends composite into the same view with identical facing.
//
// The slot-0 unit quad (corner in [0, 1], uv in [0, 1]) is still bound as the
// mesh; only the *instance* data moved from a vertex buffer to a storage pull.
//
// Texturing matches `billboard.wgsl`: the fragment stage samples the emitter's
// authored particle texture and multiplies it by the particle color. The bind
// group at `@group(2)` is the SAME per-texture bind group the CPU billboard
// binds at its `@group(1)` (the pipeline reuses the CPU texture bind-group
// layout), and an emitter whose effect authored no texture gets the shared 1x1
// white, leaving the color unchanged. Per-particle color authoring on the GPU
// backend is a separate follow-up: the spawn kernel still initializes
// `color = vec4(1, 1, 1, 1)`.

#import "particle_common.wgsl"

// Must match `struct ViewUniform` in `billboard.wgsl` (and the `VfxViewUniform`
// Rust struct) byte-for-byte: the same `VfxViewBuffer` is bound to both shaders.
struct ViewUniform {
    view_projection: mat4x4<f32>,
    // Camera world-space basis. `.xyz` used; `.w` is padding.
    camera_right: vec4<f32>,
    camera_up: vec4<f32>,
    // x = stretch factor along `up` for StretchedBillboard (0 = plain
    // billboard). y/z/w reserved.
    params: vec4<f32>,
};

@group(0) @binding(0) var<uniform> view: ViewUniform;
// Group 1: the GPU-simulated particle storage + the compacted alive-slot list.
// Both are read-only in the vertex stage (the compute pipeline owns writes).
@group(1) @binding(0) var<storage, read> particles: array<Particle>;
@group(1) @binding(1) var<storage, read> alive_indices: array<u32>;
// Group 2: the emitter's authored particle texture + the shared sampler. Layout
// is byte-identical to the CPU billboard's `@group(1)`, so both backends bind the
// same cached per-texture bind groups.
@group(2) @binding(0) var particle_texture: texture_2d<f32>;
@group(2) @binding(1) var particle_sampler: sampler;

struct VertexInput {
    // Slot 0: unit quad (the only vertex buffer; instance data is pulled).
    @location(0) corner: vec2<f32>,
    @location(1) uv: vec2<f32>,
    // Indirect-draw instance index (0 .. instance_count from indirect_args).
    @builtin(instance_index) instance: u32,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) tint: vec4<f32>,
};

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    // Pull this instance's live particle: alive_indices[N] is the compacted slot
    // for instance N, particles[slot] is its simulated state.
    let slot = alive_indices[in.instance];
    let p = particles[slot];

    // --- Camera-facing quad expansion (VERBATIM from billboard.wgsl) ---------
    // Map the [0, 1] unit-quad corner to a centered [-0.5, 0.5] offset so the
    // billboard is centered on the particle position.
    let centered = in.corner - vec2<f32>(0.5, 0.5);

    // Apply the per-particle screen-space roll. Positive rotation is CCW.
    let cos_r = cos(p.rotation);
    let sin_r = sin(p.rotation);
    let rotated = vec2<f32>(
        centered.x * cos_r - centered.y * sin_r,
        centered.x * sin_r + centered.y * cos_r,
    );

    // Optional uniform stretch along the up axis (StretchedBillboard cheap
    // approximation). stretch <= 0 leaves the quad square.
    let stretch = view.params.x;
    let up_scale = select(1.0, stretch, stretch > 0.0);

    // Expand into world space using the camera basis. `size` is the full quad
    // edge length in world units; `centered` spans [-0.5, 0.5] so the quad is
    // exactly `size` across.
    let right = view.camera_right.xyz;
    let up = view.camera_up.xyz;
    let offset = right * (rotated.x * p.size)
        + up * (rotated.y * p.size * up_scale);
    let world_pos = p.position + offset;

    let clip = view.view_projection * vec4<f32>(world_pos, 1.0);

    var out: VertexOutput;
    out.clip_position = clip;
    out.uv = in.uv;
    // Linear RGBA straight from the simulated particle (no pack/unpack round
    // trip: the GPU particle already stores a vec4 color).
    out.tint = p.color;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    // Sample the authored particle texture (the shared 1x1 white when the effect
    // authored none, which leaves the color unchanged) and modulate by the
    // particle color, alpha-blended by the pipeline's straight-alpha blend state.
    return textureSample(particle_texture, particle_sampler, in.uv) * in.tint;
}
