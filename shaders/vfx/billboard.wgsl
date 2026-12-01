// CPU particle billboard shader.
//
// Mirrors the structure of acacia-render2d's `sprite.wgsl`:
//   Vertex slot 0 = shared unit quad (corner in [0, 1], uv in [0, 1]).
//   Vertex slot 1 = per-instance ParticleInstance3D (see src/instance.rs).
//   Group 0 binding 0 = view uniform (view-projection + camera basis).
//   Group 1 binding 0 = particle texture, binding 1 = sampler.
//   Group 2 binding 0 = the drawing emitter's draw uniform (dynamic offset).
//
// The vertex stage expands the unit quad into a camera-facing billboard using
// the instance world-space `position` + `size` + screen-space `rotation` and
// the camera `right` / `up` world-space basis vectors carried in the view
// uniform. This is the proven "face the camera" construction: the quad spans
// `right * x + up * y` around the particle center, so it always presents flat
// to the viewer regardless of camera orientation.
//
// A stretched billboard (draw.stretch.z > 0) replaces the quad's up axis with
// the particle's velocity projected onto the camera plane and lengthens it to
// `size * (length_scale + speed * velocity_scale)`. Its rotation is ignored,
// since the velocity already orients it.
//
// One fragment entry point per blend mode: the pipeline's blend state and the
// fragment output together give each mode its documented equation.

#import "draw_common.wgsl"

struct VertexInput {
    // Slot 0: unit quad.
    @location(0) corner: vec2<f32>,
    @location(1) uv: vec2<f32>,
    // Slot 1: per-instance.
    @location(2) position: vec3<f32>,
    @location(3) size: f32,
    @location(4) color: u32,
    @location(5) rotation: f32,
    @location(6) uv_rect: vec4<f32>,
    @location(8) velocity: vec3<f32>,
};

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    let offset = billboard_offset(in.corner, in.size, in.rotation, in.velocity);
    let world_pos = in.position + offset;

    let clip = view.view_projection * vec4<f32>(world_pos, 1.0);

    // UV: walk from the rect's (u0, v0) to (u1, v1) across the quad.
    let uv = mix(in.uv_rect.xy, in.uv_rect.zw, in.uv);

    var out: VertexOutput;
    out.clip_position = clip;
    out.uv = uv;
    // Instance color is packed RGBA8 with R in the low byte; unpack4x8unorm
    // reads x = low byte, matching the CPU `pack_color`.
    out.tint = unpack4x8unorm(in.color);
    return out;
}

// Geometry vertex stream shared by the two modes that build their own
// triangles instead of expanding the unit quad:
//   Vertex slot 0 = CPU-built VfxGeometryVertex (see src/geometry.rs).
//   Vertex slot 1 = the same per-instance ParticleInstance3D as vs_main.
// Trail ribbons bind ONE identity instance, because their vertices are already
// world-space; mesh instancing binds the emitter's real instance buffer and
// places one mesh-local copy per particle.
struct GeometryVertexInput {
    // Slot 0: CPU-built geometry. Location 7 keeps clear of the instance block.
    @location(0) position: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(7) color: vec4<f32>,
    // Slot 1: per-instance.
    @location(2) instance_position: vec3<f32>,
    @location(3) size: f32,
    @location(4) instance_color: u32,
    @location(5) rotation: f32,
    @location(6) uv_rect: vec4<f32>,
};

@vertex
fn vs_geometry(in: GeometryVertexInput) -> VertexOutput {
    let rotated = mesh_particle_offset(in.position, in.size, in.rotation);
    let world_pos = in.instance_position + rotated;

    var out: VertexOutput;
    out.clip_position = view.view_projection * vec4<f32>(world_pos, 1.0);
    out.uv = mix(in.uv_rect.xy, in.uv_rect.zw, in.uv);
    // Vertex color carries the ribbon's per-sample taper (or the mesh's own
    // vertex color); the instance color carries the emitter's tint.
    out.tint = unpack4x8unorm(in.instance_color) * in.color;
    return out;
}
