struct SurfaceFrameParams {
    vertex_count: u32,
    vertex_words: u32,
    flags: u32,
    // First vertex whose tangent is generated; earlier ones keep theirs.
    generated_start: u32,
    triangle_offset: u32,
    _padding0: u32,
    _padding1: u32,
    _padding2: u32,
};

// Rebuild normals from the deformed positions.
const FLAG_REGENERATE_NORMALS: u32 = 1u;
// Read positions from the stream and write them to the output.
const FLAG_POSITION_STREAM: u32 = 2u;
const EPSILON: f32 = 1.1920928955078125e-7;

// Words 0..=vertex_count give each vertex's range into the incident triangle
// list that follows; triangle corners start at params.triangle_offset.
@group(0) @binding(0)
var<storage, read> topology: array<u32>;

// Invocations write only their own vertex's position, normal and tangent,
// and read only other vertices' positions and UVs.
@group(0) @binding(1)
var<storage, read_write> output_vertices: array<u32>;

@group(0) @binding(2)
var<uniform> params: SurfaceFrameParams;

// Three floats per vertex; unread without FLAG_POSITION_STREAM.
@group(0) @binding(3)
var<storage, read> stream_positions: array<f32>;

fn output_f32(word: u32) -> f32 {
    return bitcast<f32>(output_vertices[word]);
}

fn vertex_position(vertex: u32) -> vec3<f32> {
    if (params.flags & FLAG_POSITION_STREAM) != 0u {
        let word = vertex * 3u;
        return vec3<f32>(stream_positions[word], stream_positions[word + 1u], stream_positions[word + 2u]);
    }
    let word = vertex * params.vertex_words;
    return vec3<f32>(output_f32(word), output_f32(word + 1u), output_f32(word + 2u));
}

fn vertex_uv(vertex: u32) -> vec2<f32> {
    let word = vertex * params.vertex_words + 6u;
    return vec2<f32>(output_f32(word), output_f32(word + 1u));
}

fn is_finite(value: f32) -> bool {
    return (bitcast<u32>(value) & 0x7f800000u) != 0x7f800000u;
}

// The CPU mesh normalize: lengths at or below EPSILON, or not finite, fall back.
fn safe_normalize(value: vec3<f32>, fallback: vec3<f32>) -> vec3<f32> {
    let length_squared = dot(value, value);
    if !is_finite(length_squared) || length_squared <= EPSILON {
        return fallback;
    }
    return value * (1.0 / sqrt(length_squared));
}

fn fallback_tangent(normal: vec3<f32>) -> vec3<f32> {
    let axis = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(normal.y) >= 0.95);
    return safe_normalize(cross(axis, normal), vec3<f32>(1.0, 0.0, 0.0));
}

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) invocation: vec3<u32>) {
    let vertex = invocation.x;
    if vertex >= params.vertex_count {
        return;
    }
    let regenerate = (params.flags & FLAG_REGENERATE_NORMALS) != 0u;
    let generate_tangent = vertex >= params.generated_start;

    // Area-weighted face normals and per-face UV tangents, summed over the
    // incident triangles in index order as the CPU generators do.
    var normal_sum = vec3<f32>(0.0);
    var tangent_sum = vec3<f32>(0.0);
    var bitangent_sum = vec3<f32>(0.0);
    let references = params.vertex_count + 1u;
    for (var reference = topology[vertex]; reference < topology[vertex + 1u]; reference += 1u) {
        let corner = params.triangle_offset + topology[references + reference] * 3u;
        let i0 = topology[corner];
        let i1 = topology[corner + 1u];
        let i2 = topology[corner + 2u];
        let p0 = vertex_position(i0);
        let e1 = vertex_position(i1) - p0;
        let e2 = vertex_position(i2) - p0;
        if regenerate {
            normal_sum += cross(e1, e2);
        }
        if generate_tangent {
            let uv0 = vertex_uv(i0);
            let duv1 = vertex_uv(i1) - uv0;
            let duv2 = vertex_uv(i2) - uv0;
            let det = duv1.x * duv2.y - duv1.y * duv2.x;
            if is_finite(det) && abs(det) > EPSILON {
                let inverse_det = 1.0 / det;
                tangent_sum += (e1 * duv2.y - e2 * duv1.y) * inverse_det;
                bitangent_sum += (e2 * duv1.x - e1 * duv2.x) * inverse_det;
            }
        }
    }

    let word = vertex * params.vertex_words;
    if (params.flags & FLAG_POSITION_STREAM) != 0u {
        let position = vertex_position(vertex);
        output_vertices[word] = bitcast<u32>(position.x);
        output_vertices[word + 1u] = bitcast<u32>(position.y);
        output_vertices[word + 2u] = bitcast<u32>(position.z);
    }
    var normal = vec3<f32>(output_f32(word + 3u), output_f32(word + 4u), output_f32(word + 5u));
    if regenerate {
        normal = safe_normalize(normal_sum, vec3<f32>(0.0, 1.0, 0.0));
        output_vertices[word + 3u] = bitcast<u32>(normal.x);
        output_vertices[word + 4u] = bitcast<u32>(normal.y);
        output_vertices[word + 5u] = bitcast<u32>(normal.z);
    }

    var tangent: vec3<f32>;
    var handedness: f32;
    let unit_normal = safe_normalize(normal, vec3<f32>(0.0, 1.0, 0.0));
    if generate_tangent {
        let projected = tangent_sum - unit_normal * dot(unit_normal, tangent_sum);
        tangent = safe_normalize(projected, fallback_tangent(unit_normal));
        handedness = select(1.0, -1.0, dot(cross(unit_normal, tangent), bitangent_sum) < 0.0);
    } else if regenerate {
        // A kept tangent is orthonormalized against the rebuilt normal.
        let kept = vec4<f32>(
            output_f32(word + 12u),
            output_f32(word + 13u),
            output_f32(word + 14u),
            output_f32(word + 15u),
        );
        let projected = kept.xyz - unit_normal * dot(unit_normal, kept.xyz);
        tangent = safe_normalize(projected, fallback_tangent(unit_normal));
        let negative = is_finite(kept.w) && (bitcast<u32>(kept.w) & 0x80000000u) != 0u;
        handedness = select(1.0, -1.0, negative);
    } else {
        return;
    }
    output_vertices[word + 12u] = bitcast<u32>(tangent.x);
    output_vertices[word + 13u] = bitcast<u32>(tangent.y);
    output_vertices[word + 14u] = bitcast<u32>(tangent.z);
    output_vertices[word + 15u] = bitcast<u32>(handedness);
}
