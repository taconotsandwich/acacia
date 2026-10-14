// GPU particle spawn kernel (Phase 2).
//
// COMPILE-VERIFIED ONLY (no GPU in CI; validated via the naga parse test).
//
// One thread per particle to spawn this frame. The CPU computes `spawn_count`
// (continuous-rate accumulator + bursts + scripted emits, clamped to free slots
// and the budget) and uploads it in `SimParams`; this kernel pulls free slots
// off the `dead_indices` free-list and initializes them from the spawn params.
//
// Free-list protocol (shared with particle_compact.wgsl):
//   dead_indices[0]      = atomic free-slot count (how many indices follow)
//   dead_indices[1 + k]  = a free particle slot index
// A spawn thread atomically decrements the count to claim the slot on top of
// the stack. If the stack is empty (count underflows), the thread does nothing.

#import "particle_common.wgsl"

// One triangle prepared for area-weighted mesh-surface sampling. Matches
// `MeshTriangleGpu` in `shape.rs` byte-for-byte (96 bytes, six vec4 lanes): each
// lane carries a vec3 payload plus a scalar tail. `p0_area.w` is the inclusive
// cumulative-area prefix sum through this triangle, so a single binary search
// over this array picks a triangle proportional to its area (the GPU analogue of
// the CPU `partition_point` over `SampleTriangle::cumulative_area`).
struct MeshTriangle {
    p0_area: vec4<f32>, // xyz = vertex 0 position, w = cumulative area
    p1: vec4<f32>,      // xyz = vertex 1 position
    p2: vec4<f32>,      // xyz = vertex 2 position
    n0: vec4<f32>,      // xyz = vertex 0 normal
    n1: vec4<f32>,      // xyz = vertex 1 normal
    n2: vec4<f32>,      // xyz = vertex 2 normal
};

@group(0) @binding(0) var<uniform> params: SimParams;
@group(0) @binding(1) var<storage, read_write> particles: array<Particle>;
@group(0) @binding(2) var<storage, read_write> dead_indices: array<atomic<u32>>;
// Mesh-surface triangles (read-only). Always bound to keep the bind-group layout
// uniform across shapes — a 1-element dummy when the emitter is not MeshSurface
// (`params.mesh_triangle_count == 0`), in which case the kernel never reads it.
// This is the spawn pass's THIRD storage buffer (particles + dead_indices +
// mesh_triangles), within the downlevel maxStorageBuffersPerShaderStage = 4 cap.
@group(0) @binding(3) var<storage, read> mesh_triangles: array<MeshTriangle>;

fn rand_range(seed: u32, lo: f32, hi: f32) -> f32 {
    return lo + (hi - lo) * rand_unit(hash_u32(seed));
}

// A single hashed uniform in [0, 1) from a base seed and a salt. Each shape draw
// below uses a distinct salt so the draws are independent — the GPU analogue of
// consecutive CPU `Rng::next_f32()` calls (statistical parity, not bit-equality).
fn rand_salt(seed: u32, salt: u32) -> f32 {
    return rand_unit(hash_u32(seed ^ salt));
}

// A point on the unit sphere, matching the CPU `Rng::unit_sphere`: z uniform in
// [-1, 1], azimuth uniform in [0, TAU), radius = sqrt(1 - z*z). Two independent
// hashed draws (salts a/b).
fn hashed_unit_sphere(seed: u32, salt_a: u32, salt_b: u32) -> vec3<f32> {
    let z = rand_salt(seed, salt_a) * 2.0 - 1.0;
    let angle = rand_salt(seed, salt_b) * 6.2831853071795864;
    let r = sqrt(max(1.0 - z * z, 0.0));
    return vec3<f32>(r * cos(angle), r * sin(angle), z);
}

// One of the six axis-aligned box face normals, picked uniformly — matches the
// CPU `random_box_face_normal` (`next_u32() % 6` -> +X,-X,+Y,-Y,+Z,-Z).
fn hashed_box_face_normal(seed: u32, salt: u32) -> vec3<f32> {
    let f = hash_u32(seed ^ salt) % 6u;
    switch (f) {
        case 0u: { return vec3<f32>(1.0, 0.0, 0.0); }
        case 1u: { return vec3<f32>(-1.0, 0.0, 0.0); }
        case 2u: { return vec3<f32>(0.0, 1.0, 0.0); }
        case 3u: { return vec3<f32>(0.0, -1.0, 0.0); }
        case 4u: { return vec3<f32>(0.0, 0.0, 1.0); }
        default: { return vec3<f32>(0.0, 0.0, -1.0); }
    }
}

const TAU: f32 = 6.2831853071795864;
// Shape-kind discriminants (must match `ShapeKind` in gpu/mod.rs).
const SHAPE_POINT: u32 = 0u;
const SHAPE_SPHERE: u32 = 1u;
const SHAPE_HEMISPHERE: u32 = 2u;
const SHAPE_CONE: u32 = 3u;
const SHAPE_BOX: u32 = 4u;
const SHAPE_MESH_SURFACE: u32 = 5u;

// Area-weighted sample on a mesh surface, reproducing the CPU `MeshSampleData::
// sample` (shape.rs). Picks a triangle proportional to its area via a binary
// search over the cumulative-area prefix sums, samples uniform barycentric
// coordinates (the CPU's reflection method: if u+v>1, reflect both — NOT the
// 1-sqrt(u) form), then returns the interpolated position and the normalized
// interpolated vertex normal. With no triangles (count == 0) it falls back to the
// Point behavior (origin + random unit-sphere dir), matching the CPU
// `MeshSurface`-without-data path. Randomness uses distinct salts so the draws are
// independent (statistical parity with the CPU sequential `Rng`, not bit-equality).
fn sample_mesh_surface(seed: u32) -> array<vec3<f32>, 2> {
    let count = params.mesh_triangle_count;
    if (count == 0u) {
        // No usable triangles: Point fallback (origin + random unit-sphere dir).
        let dir = hashed_unit_sphere(seed, 0x41u, 0x42u);
        return array<vec3<f32>, 2>(vec3<f32>(0.0), dir);
    }

    // Total area is the LAST triangle's inclusive cumulative area. Draw a uniform
    // target in [0, total_area), exactly like the CPU `rng.next_f32()*total_area`.
    // (`target` is a reserved WGSL keyword, hence `area_target`.)
    let total_area = mesh_triangles[count - 1u].p0_area.w;
    let area_target = rand_salt(seed, 0x91u) * total_area;

    // Binary search for the first triangle whose cumulative area is >= the target
    // (the GPU analogue of the CPU `partition_point(|t| t.cumulative_area < target)`,
    // which returns that same index). `hi` is exclusive; the result is clamped to
    // the last triangle so a target == total_area (or FP slop) stays in range.
    var lo = 0u;
    var hi = count;
    loop {
        if (lo >= hi) { break; }
        let mid = lo + (hi - lo) / 2u;
        if (mesh_triangles[mid].p0_area.w < area_target) {
            lo = mid + 1u;
        } else {
            hi = mid;
        }
    }
    let idx = min(lo, count - 1u);
    let tri = mesh_triangles[idx];

    // Uniform barycentric coordinates over the triangle (CPU reflection method).
    var u = rand_salt(seed, 0x92u);
    var v = rand_salt(seed, 0x93u);
    if (u + v > 1.0) {
        u = 1.0 - u;
        v = 1.0 - v;
    }
    let w = 1.0 - u - v;

    let p0 = tri.p0_area.xyz;
    let pos = p0 * w + tri.p1.xyz * u + tri.p2.xyz * v;

    // Interpolated vertex normal -> normalized. The CPU duplicates the face normal
    // across all three vertices for a mesh without normals, so this collapses to
    // the face normal in that case; with authored normals it matches the CPU
    // `(n0*w + n1*u + n2*v).normalize_or_zero()`.
    var normal = tri.n0.xyz * w + tri.n1.xyz * u + tri.n2.xyz * v;
    let nlen = length(normal);
    if (nlen > 0.0) {
        normal = normal / nlen;
    } else {
        // CPU falls back to UP_3D (+Y) when the interpolated normal cancels out.
        normal = vec3<f32>(0.0, 1.0, 0.0);
    }
    return array<vec3<f32>, 2>(pos, normal);
}

// Sample a (local spawn position, unit direction) pair for the emitter shape in
// `params.shape_kind`, reproducing the CPU `EmitterShape3D::sample` formulas
// (volume/area-uniform). Randomness is driven by the per-particle hashed `seed`
// with distinct salts per draw; this is STATISTICAL parity with the CPU
// sequential `Rng` (same distribution bounds), not per-particle equality.
fn sample_shape(seed: u32) -> array<vec3<f32>, 2> {
    let sp = params.shape_params;
    switch (params.shape_kind) {
        // Sphere: volume-uniform radius r * cbrt(u), outward direction.
        case SHAPE_SPHERE: {
            let dir = hashed_unit_sphere(seed, 0x51u, 0x52u);
            let radius = sp.x;
            let r = radius * pow(rand_salt(seed, 0x53u), 1.0 / 3.0);
            let pos = dir * r;
            // Outward from the center; fall back to the surface dir at r == 0
            // (mirrors the CPU `pos.normalize_or_zero()` + `dir` fallback).
            var out = dir;
            if (length(pos) > 0.0) { out = normalize(pos); }
            return array<vec3<f32>, 2>(pos, out);
        }
        // Hemisphere: same as Sphere but reflected into the upper (+Y) half.
        case SHAPE_HEMISPHERE: {
            var dir = hashed_unit_sphere(seed, 0x61u, 0x62u);
            if (dir.y < 0.0) { dir.y = -dir.y; }
            let radius = sp.x;
            let r = radius * pow(rand_salt(seed, 0x63u), 1.0 / 3.0);
            let pos = dir * r;
            var out = dir;
            if (length(pos) > 0.0) { out = normalize(pos); }
            return array<vec3<f32>, 2>(pos, out);
        }
        // Cone: area-uniform base disk position + cosine-cap +Y direction.
        case SHAPE_CONE: {
            let angle = clamp(sp.x, 0.0, 3.1415926535897932);
            let radius = sp.y;
            let theta = rand_salt(seed, 0x71u) * TAU;
            let disk_r = radius * sqrt(rand_salt(seed, 0x72u));
            let pos = vec3<f32>(disk_r * cos(theta), 0.0, disk_r * sin(theta));
            // Uniform over the spherical cap: cos(phi) in [cos(angle), 1].
            let cos_angle = cos(angle);
            let cos_phi = cos_angle + (1.0 - cos_angle) * rand_salt(seed, 0x73u);
            let sin_phi = sqrt(max(1.0 - cos_phi * cos_phi, 0.0));
            let azimuth = rand_salt(seed, 0x74u) * TAU;
            let dir = vec3<f32>(sin_phi * cos(azimuth), cos_phi, sin_phi * sin(azimuth));
            return array<vec3<f32>, 2>(pos, normalize(dir));
        }
        // Box: uniform within half-extents, outward face normal.
        case SHAPE_BOX: {
            let pos = vec3<f32>(
                rand_range(seed ^ 0x81u, -sp.x, sp.x),
                rand_range(seed ^ 0x82u, -sp.y, sp.y),
                rand_range(seed ^ 0x83u, -sp.z, sp.z),
            );
            let dir = hashed_box_face_normal(seed, 0x84u);
            return array<vec3<f32>, 2>(pos, dir);
        }
        // MeshSurface: area-weighted point on the bound mesh, interpolated normal.
        case SHAPE_MESH_SURFACE: {
            return sample_mesh_surface(seed);
        }
        // Point (and 2D fallbacks): origin + random unit-sphere dir.
        default: {
            let dir = hashed_unit_sphere(seed, 0x41u, 0x42u);
            return array<vec3<f32>, 2>(vec3<f32>(0.0), dir);
        }
    }
}

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x;
    if (i >= params.spawn_count) {
        return;
    }

    // Claim a free slot off the top of the dead-index stack. The free count is
    // at dead_indices[0]; the stack entries are at [1 ..= count], so a valid pop
    // returns an old count `prev` in [1, capacity] and the claimed slot lives at
    // dead_indices[prev].
    //
    // `atomicSub` returns the value BEFORE the subtract. When more spawn threads
    // run than there are free slots, the extra threads see `prev == 0u` or, once
    // the counter wraps past zero under the concurrent race, a huge `prev`
    // (~u32::MAX). Treat BOTH as a failed pop: there is no slot, so restore the
    // count and bail WITHOUT touching `dead_indices[prev]` (which would be a
    // wild out-of-bounds read) and WITHOUT writing a particle. Only `prev` in
    // [1, capacity] indexes a real free slot. This makes over-pop safe even under
    // the race (W2/C).
    let prev = atomicSub(&dead_indices[0], 1u);
    if (prev == 0u || prev > params.capacity) {
        // Stack was empty (or wrapped); undo and bail (no slot to spawn into).
        atomicAdd(&dead_indices[0], 1u);
        return;
    }
    let slot = atomicLoad(&dead_indices[prev]);
    if (slot >= params.capacity) {
        return;
    }

    // Deterministic per-particle seed from the emitter base seed + thread index.
    let seed = hash_u32(params.spawn_base_seed ^ (i * 0x9e3779b9u));

    let r = params.speed_lifetime_range;
    let speed = rand_range(seed ^ 0x1234u, r.x, r.y);
    let lifetime = rand_range(seed ^ 0x5678u, r.z, r.w);

    // Sample the emitter shape for a local spawn position + unit direction,
    // reproducing the CPU `EmitterShape3D::sample` math (statistical parity via
    // the per-particle hashed seed). MeshSurface samples the bound mesh-triangle
    // buffer; 2D-only shapes fall back to Point (origin + random unit-sphere dir).
    let sampled = sample_shape(seed);
    // Rotate the local sample into the emitter's world frame (the CPU spawn
    // path rotates both the position and the direction).
    let local_pos = quat_rotate(params.emitter_rotation, sampled[0]);
    let dir = quat_rotate(params.emitter_rotation, sampled[1]);

    var p: Particle;
    // Rotated shape position translated into the emitter's world frame (the
    // CPU spawn path adds the emitter world position to the rotated sample).
    p.position = params.emitter_position + local_pos;
    p.age = 0.0;
    // Initial inherited velocity, folded in once at spawn (InheritMode::Initial).
    // `inherit_initial_factor` is 0.0 unless an `Initial` modifier is present, so
    // with no modifier the particle inherits no emitter velocity (CPU parity).
    p.velocity = dir * speed + params.emitter_velocity * params.inherit_initial_factor;
    p.lifetime = lifetime;
    // Author the start color/size/rotation from SimParams (CPU spawn defaults are
    // opaque white / 1.0 / 0.0; see `ParticleBuffer::push`). Over-lifetime
    // modifiers may overwrite color/size/rotation in the sim pass.
    p.color = params.start_color;
    p.size = params.start_size;
    p.rotation = params.start_rotation;
    p.seed = seed;
    p.flags = PARTICLE_ALIVE;

    particles[slot] = p;
}
