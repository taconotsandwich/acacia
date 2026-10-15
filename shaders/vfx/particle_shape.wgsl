// Emitter shape sampling for the GPU spawn kernels.
//
// Imported after `particle_common.wgsl` by the kernels that spawn particles.
// The importer declares the two bindings this reads:
//
//   var<uniform> program: GpuProgram;                     the spawning effect
//   var<storage, read> mesh_triangles: array<MeshTriangle>;   its surface mesh
//
// Mirrors `CompiledShape::sample_3d` (`compiled/shape.rs`) and
// `SurfaceSamples::sample_hashed` (`shape.rs`).

// One packed mesh-surface triangle (`MeshTriangleGpu` in `shape.rs`).
struct MeshTriangle {
    p0_area: vec4<f32>, // xyz = vertex 0 position, w = cumulative area
    p1: vec4<f32>,
    p2: vec4<f32>,
    n0: vec4<f32>,
    n1: vec4<f32>,
    n2: vec4<f32>,
};

// --- Shape sampling ---

struct ShapeSample {
    position: vec3<f32>,
    direction: vec3<f32>,
};

// `compiled::pick_weighted` over three weights.
fn pick_weighted3(weights: vec3<f32>, u: f32) -> u32 {
    let total = weights.x + weights.y + weights.z;
    if (total <= 0.0 || !is_finite_f32(total)) {
        return 0u;
    }
    var target_value = u * total;
    for (var i = 0u; i < 3u; i = i + 1u) {
        if (target_value < weights[i]) {
            return i;
        }
        target_value = target_value - weights[i];
    }
    return 2u;
}

// The six box face normals in `BOX_FACES` order.
fn box_face(index: u32) -> vec3<f32> {
    switch (index) {
        case 0u: { return vec3<f32>(1.0, 0.0, 0.0); }
        case 1u: { return vec3<f32>(-1.0, 0.0, 0.0); }
        case 2u: { return vec3<f32>(0.0, 1.0, 0.0); }
        case 3u: { return vec3<f32>(0.0, -1.0, 0.0); }
        case 4u: { return vec3<f32>(0.0, 0.0, 1.0); }
        default: { return vec3<f32>(0.0, 0.0, -1.0); }
    }
}

// `compiled::sample_box`.
fn sample_box(half: vec3<f32>, emit_from: u32, seed: u32) -> ShapeSample {
    var position = vec3<f32>(
        rand_range(seed, 0x81u, -half.x, half.x),
        rand_range(seed, 0x82u, -half.y, half.y),
        rand_range(seed, 0x83u, -half.z, half.z),
    );
    let face = box_face(rand_bits(seed, 0x84u) % 6u);
    if (emit_from == EMIT_FROM_VOLUME) {
        return ShapeSample(position, face);
    }
    if (emit_from == EMIT_FROM_SHELL) {
        // A face, picked in proportion to its area, then pinned to it.
        let areas = vec3<f32>(half.y * half.z, half.x * half.z, half.x * half.y);
        let axis = pick_weighted3(areas, rand_channel(seed, CHANNEL_EMIT_FROM));
        let positive = (rand_bits(seed, CHANNEL_EMIT_FROM + 1u) & 1u) == 0u;
        let sign = select(-1.0, 1.0, positive);
        position[axis] = half[axis] * sign;
        return ShapeSample(position, box_face(axis * 2u + select(1u, 0u, positive)));
    }
    // An edge, picked in proportion to its length, running along `axis` with
    // the other two coordinates pinned to a corner.
    let axis = pick_weighted3(half, rand_channel(seed, CHANNEL_EMIT_FROM));
    let corner = rand_bits(seed, CHANNEL_EMIT_FROM + 1u);
    var normal = vec3<f32>(0.0);
    var bit = 0u;
    for (var other = 0u; other < 3u; other = other + 1u) {
        if (other == axis) {
            continue;
        }
        let sign = select(-1.0, 1.0, ((corner >> bit) & 1u) == 0u);
        position[other] = half[other] * sign;
        normal[other] = sign;
        bit = bit + 1u;
    }
    return ShapeSample(position, normalize_or(normal, face));
}

// `SurfaceSamples::sample_hashed`; with no triangles, the point fallback.
fn sample_mesh_surface(seed: u32) -> ShapeSample {
    let count = program.shape.head.w;
    if (count == 0u) {
        return ShapeSample(vec3<f32>(0.0), rand_unit_sphere(seed, 0x41u, 0x42u));
    }
    let total_area = mesh_triangles[count - 1u].p0_area.w;
    let area_target = rand_channel(seed, 0x91u) * total_area;
    var lo = 0u;
    var hi = count;
    loop {
        if (lo >= hi) {
            break;
        }
        let mid = lo + (hi - lo) / 2u;
        if (mesh_triangles[mid].p0_area.w < area_target) {
            lo = mid + 1u;
        } else {
            hi = mid;
        }
    }
    let tri = mesh_triangles[min(lo, count - 1u)];
    var u = rand_channel(seed, 0x92u);
    var v = rand_channel(seed, 0x93u);
    if (u + v > 1.0) {
        u = 1.0 - u;
        v = 1.0 - v;
    }
    let w = 1.0 - u - v;
    let position = tri.p0_area.xyz * w + tri.p1.xyz * u + tri.p2.xyz * v;
    let normal = normalize_or(
        tri.n0.xyz * w + tri.n1.xyz * u + tri.n2.xyz * v,
        vec3<f32>(0.0, 1.0, 0.0),
    );
    return ShapeSample(position, normal);
}

// `CompiledShape::sample_3d`.
fn sample_shape(seed: u32) -> ShapeSample {
    let shape = program.shape;
    let volume = shape.head.y == EMIT_FROM_VOLUME;
    let arc = shape.options.x;
    var sample: ShapeSample;
    switch (shape.head.x) {
        case SHAPE_SPHERE, SHAPE_HEMISPHERE: {
            let hemisphere = shape.head.x == SHAPE_HEMISPHERE;
            let base = select(0x51u, 0x61u, hemisphere);
            var dir = rand_unit_sphere(seed, base, base + 1u);
            if (hemisphere && dir.y < 0.0) {
                dir.y = -dir.y;
            }
            let radius = shape.size.x;
            var r = radius;
            if (volume) {
                r = radius * pow(rand_channel(seed, base + 2u), 1.0 / 3.0);
            }
            let position = dir * r;
            let out = normalize_or_zero(position);
            let degenerate = out.x == 0.0 && out.y == 0.0 && out.z == 0.0;
            sample = ShapeSample(position, select(out, dir, degenerate));
        }
        case SHAPE_CONE: {
            let angle = shape.size.x;
            let radius = shape.size.y;
            let theta = rand_channel(seed, 0x71u) * arc;
            var disk = radius;
            if (volume) {
                disk = radius * sqrt(rand_channel(seed, 0x72u));
            }
            let position = vec3<f32>(disk * cos(theta), 0.0, disk * sin(theta));
            let cos_angle = cos(angle);
            let cos_phi = cos_angle + (1.0 - cos_angle) * rand_channel(seed, 0x73u);
            let sin_phi = sqrt(max(1.0 - cos_phi * cos_phi, 0.0));
            let azimuth = rand_channel(seed, 0x74u) * arc;
            let dir = vec3<f32>(sin_phi * cos(azimuth), cos_phi, sin_phi * sin(azimuth));
            sample = ShapeSample(position, normalize_or_zero(dir));
        }
        case SHAPE_BOX: {
            sample = sample_box(shape.size.xyz, shape.head.y, seed);
        }
        case SHAPE_MESH_SURFACE: {
            sample = sample_mesh_surface(seed);
        }
        default: {
            sample = ShapeSample(vec3<f32>(0.0), rand_unit_sphere(seed, 0x41u, 0x42u));
        }
    }
    if (shape.head.z == 0u) {
        return sample;
    }
    let position = quat_rotate(shape.rotation, sample.position * shape.scale.xyz) + shape.offset.xyz;
    var direction = normalize_or(quat_rotate(shape.rotation, sample.direction), sample.direction);
    let spherize = shape.options.z;
    if (spherize > 0.0) {
        let out = normalize_or_zero(position);
        if (!(out.x == 0.0 && out.y == 0.0 && out.z == 0.0)) {
            direction = normalize_or(direction * (1.0 - spherize) + out * spherize, out);
        }
    }
    let randomize = shape.options.y;
    if (randomize > 0.0) {
        let other = rand_unit_sphere(
            seed,
            CHANNEL_RANDOMIZE_DIRECTION,
            CHANNEL_RANDOMIZE_DIRECTION + 1u,
        );
        direction = normalize_or(direction * (1.0 - randomize) + other * randomize, other);
    }
    return ShapeSample(position, direction);
}
