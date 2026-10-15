// GPU particle draws.
//
// The GPU analogue of `billboard.wgsl`: the same view uniform, texture group,
// per-emitter draw uniform and blend-mode fragment entry points, with each
// instance's particle pulled from the simulation's storage buffers instead of
// a CPU-built instance buffer. `@builtin(instance_index)` runs over the live
// particles (the indirect draw's instance count, written by the compact
// kernel), in draw order once `particle_sort.wgsl` has sorted the list.
//
//   vs_billboard  the unit quad (slot 0) as a camera-facing or velocity-
//                 stretched billboard, with the texture-sheet cell
//   vs_mesh       the effect's mesh (slot 0, `VfxGeometryVertex`) per particle
//   vs_trail      a ribbon through the particle's trail history; no vertex
//                 buffer, the 16 ribbon vertices are indexed by vertex_index
//
// Each mirrors its CPU counterpart: `instance::build_instances` and
// `vs_main`, `vs_geometry`, and `geometry::build_trail_ribbons`.

#import "particle_common.wgsl"
#import "particle_values.wgsl"

struct ViewUniform {
    view_projection: mat4x4<f32>,
    camera_right: vec4<f32>,
    camera_up: vec4<f32>,
    params: vec4<f32>,
};

struct DrawUniform {
    // x = stretch length scale, y = stretch velocity scale, z = 1 for a
    // stretched billboard (0 otherwise), w reserved.
    stretch: vec4<f32>,
};

// One GPU emitter's draw state. Must match `GpuDrawEmitter` in
// `gpu/program.rs`.
struct DrawEmitter {
    // xyz = emitter world position, w = 1 when particles are stored in the
    // emitter's frame
    position: vec4<f32>,
    // emitter world rotation (unit quaternion)
    rotation: vec4<f32>,
    // x = columns, y = rows of the texture sheet (0 = whole texture)
    sheet: vec4<u32>,
};

@group(0) @binding(0) var<uniform> view: ViewUniform;
@group(1) @binding(0) var particle_texture: texture_2d<f32>;
@group(1) @binding(1) var particle_sampler: sampler;
@group(2) @binding(0) var<uniform> draw: DrawUniform;
@group(3) @binding(0) var<uniform> emitter: DrawEmitter;
@group(3) @binding(1) var<storage, read> particles: array<Particle>;
@group(3) @binding(2) var<storage, read> alive_indices: array<u32>;
@group(3) @binding(3) var<storage, read> trails: array<vec4<f32>>;
@group(3) @binding(4) var<uniform> program: GpuProgram;
@group(3) @binding(5) var luts: texture_2d<f32>;

const TRAIL_SAMPLES: u32 = 8u;

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) tint: vec4<f32>,
};

fn particle_for(instance: u32) -> Particle {
    return particles[alive_indices[instance]];
}

fn is_local() -> bool {
    return emitter.position.w > 0.5;
}

fn to_world_point(point: vec3<f32>) -> vec3<f32> {
    if (is_local()) {
        return quat_rotate(emitter.rotation, point) + emitter.position.xyz;
    }
    return point;
}

fn to_world_vector(vector: vec3<f32>) -> vec3<f32> {
    if (is_local()) {
        return quat_rotate(emitter.rotation, vector);
    }
    return vector;
}

// `instance::uv_rect_for_frame`.
fn uv_rect(frame: f32) -> vec4<f32> {
    let columns = emitter.sheet.x;
    let rows = emitter.sheet.y;
    if (columns == 0u || rows == 0u) {
        return vec4<f32>(0.0, 0.0, 1.0, 1.0);
    }
    let total = columns * rows;
    let cell = min(u32(max(frame, 0.0)), total - 1u);
    let cw = 1.0 / f32(columns);
    let ch = 1.0 / f32(rows);
    let u0 = f32(cell % columns) * cw;
    let v0 = f32(cell / columns) * ch;
    return vec4<f32>(u0, v0, u0 + cw, v0 + ch);
}

struct QuadInput {
    @location(0) corner: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @builtin(instance_index) instance: u32,
};

@vertex
fn vs_billboard(in: QuadInput) -> VertexOutput {
    let p = particle_for(in.instance);
    let position = to_world_point(p.position);
    let velocity = to_world_vector(p.velocity);
    let centered = in.corner - vec2<f32>(0.5, 0.5);
    let right = view.camera_right.xyz;
    let up = view.camera_up.xyz;
    var offset: vec3<f32>;
    if (draw.stretch.z > 0.5) {
        let planar = vec2<f32>(dot(velocity, right), dot(velocity, up));
        let planar_length = length(planar);
        var along = up;
        var across = right;
        if (planar_length > 1e-6) {
            let direction = planar / planar_length;
            along = right * direction.x + up * direction.y;
            across = right * direction.y - up * direction.x;
        }
        let extent = p.size * (draw.stretch.x + length(velocity) * draw.stretch.y);
        offset = across * (centered.x * p.size) + along * (centered.y * extent);
    } else {
        let cos_r = cos(p.rotation);
        let sin_r = sin(p.rotation);
        let rotated = vec2<f32>(
            centered.x * cos_r - centered.y * sin_r,
            centered.x * sin_r + centered.y * cos_r,
        );
        offset = right * (rotated.x * p.size) + up * (rotated.y * p.size);
    }
    let rect = uv_rect(p.frame);
    var out: VertexOutput;
    out.clip_position = view.view_projection * vec4<f32>(position + offset, 1.0);
    out.uv = mix(rect.xy, rect.zw, in.uv);
    out.tint = p.color;
    return out;
}

struct MeshInput {
    @location(0) position: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(7) color: vec4<f32>,
    @builtin(instance_index) instance: u32,
};

@vertex
fn vs_mesh(in: MeshInput) -> VertexOutput {
    let p = particle_for(in.instance);
    let scaled = in.position * p.size;
    let cos_r = cos(p.rotation);
    let sin_r = sin(p.rotation);
    let rotated = vec3<f32>(
        scaled.x * cos_r + scaled.z * sin_r,
        scaled.y,
        -scaled.x * sin_r + scaled.z * cos_r,
    );
    let rect = uv_rect(p.frame);
    var out: VertexOutput;
    out.clip_position = view.view_projection * vec4<f32>(to_world_point(p.position) + rotated, 1.0);
    out.uv = mix(rect.xy, rect.zw, in.uv);
    out.tint = p.color * in.color;
    return out;
}

struct TrailInput {
    @builtin(vertex_index) vertex: u32,
    @builtin(instance_index) instance: u32,
};

fn trail_sample(slot: u32, k: u32) -> vec3<f32> {
    return to_world_point(trails[slot * TRAIL_SAMPLES + min(k, TRAIL_SAMPLES - 1u)].xyz);
}

// `Vec3::any_orthonormal_vector`.
fn any_orthonormal(v: vec3<f32>) -> vec3<f32> {
    let sign = select(-1.0, 1.0, v.z >= 0.0);
    let a = -1.0 / (sign + v.z);
    let b = v.x * v.y * a;
    return vec3<f32>(b, sign + v.y * v.y * a, -v.y);
}

@vertex
fn vs_trail(in: TrailInput) -> VertexOutput {
    let slot = alive_indices[in.instance];
    let p = particles[slot];
    let j = min(in.vertex / 2u, TRAIL_SAMPLES - 1u);
    let outer = (in.vertex & 1u) == 1u;
    let last = TRAIL_SAMPLES - 1u;

    var facing = normalize_or_zero(cross(view.camera_right.xyz, view.camera_up.xyz));
    if (facing.x == 0.0 && facing.y == 0.0 && facing.z == 0.0) {
        facing = vec3<f32>(0.0, 0.0, 1.0);
    }
    // The side axis carries forward from the last sample with a travel
    // direction, as the CPU builder's running `side` does.
    var side = any_orthonormal(facing);
    for (var k = 0u; k <= j; k = k + 1u) {
        let ahead = trail_sample(slot, select(k - 1u, 0u, k == 0u));
        let behind = trail_sample(slot, min(k + 1u, last));
        let across = cross(ahead - behind, facing);
        if (dot(across, across) > 1.1920929e-7) {
            side = normalize(across);
        }
    }
    let here = trail_sample(slot, j);
    let t = f32(j) / f32(last);
    let width = value_scalar(program.flags.y, t, p.seed, CHANNEL_TRAIL_WIDTH);
    let half = p.size * width * 0.5;
    var out: VertexOutput;
    var position = here - side * half;
    var u = 0.0;
    if (outer) {
        position = here + side * half;
        u = 1.0;
    }
    out.clip_position = view.view_projection * vec4<f32>(position, 1.0);
    out.uv = vec2<f32>(u, t);
    out.tint = vec4<f32>(p.color.rgb, p.color.a * (1.0 - t));
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let sampled = textureSample(particle_texture, particle_sampler, in.uv);
    return sampled * in.tint;
}

@fragment
fn fs_premultiplied(in: VertexOutput) -> @location(0) vec4<f32> {
    let sampled = textureSample(particle_texture, particle_sampler, in.uv);
    let tint = vec4<f32>(in.tint.rgb * in.tint.a, in.tint.a);
    return sampled * tint;
}

@fragment
fn fs_multiply(in: VertexOutput) -> @location(0) vec4<f32> {
    let color = textureSample(particle_texture, particle_sampler, in.uv) * in.tint;
    return vec4<f32>(color.rgb * color.a, color.a);
}
