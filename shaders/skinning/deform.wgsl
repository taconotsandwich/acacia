struct DeformationParams {
    vertex_count: u32,
    matrix_count: u32,
    matrix_offset: u32,
    vertex_words: u32,
    morph_offset: u32,
    morph_count: u32,
    morph_vertex_count: u32,
    flags: u32,
};

// Copy the output to the previous buffer before deforming.
const FLAG_HISTORY: u32 = 1u;
// Blend the morphed vertex through the skin matrices.
const FLAG_SKINNED: u32 = 2u;
// Words per vertex per target in the shared delta buffer.
const MORPH_DELTA_WORDS: u32 = 6u;
const EPSILON: f32 = 1.1920928955078125e-7;

@group(0) @binding(0)
var<storage, read> base_vertices: array<u32>;

@group(0) @binding(1)
var<storage, read> deformation_inputs: array<u32>;

@group(0) @binding(2)
var<storage, read_write> output_vertices: array<u32>;

@group(0) @binding(4)
var<storage, read_write> previous_vertices: array<u32>;

// Position and normal deltas of every target, target after target.
@group(0) @binding(5)
var<storage, read> morph_deltas: array<f32>;

@group(0) @binding(3)
var<uniform> params: DeformationParams;

fn input_f32(word: u32) -> f32 {
    return bitcast<f32>(deformation_inputs[word]);
}

fn base_f32(word: u32) -> f32 {
    return bitcast<f32>(base_vertices[word]);
}

fn base_vec3(word: u32) -> vec3<f32> {
    return vec3<f32>(base_f32(word), base_f32(word + 1u), base_f32(word + 2u));
}

fn delta_vec3(word: u32) -> vec3<f32> {
    return vec3<f32>(morph_deltas[word], morph_deltas[word + 1u], morph_deltas[word + 2u]);
}

fn skin_matrix(joint: u32) -> mat4x4<f32> {
    let word = params.matrix_offset + joint * 16u;
    return mat4x4<f32>(
        vec4<f32>(input_f32(word), input_f32(word + 1u), input_f32(word + 2u), input_f32(word + 3u)),
        vec4<f32>(input_f32(word + 4u), input_f32(word + 5u), input_f32(word + 6u), input_f32(word + 7u)),
        vec4<f32>(input_f32(word + 8u), input_f32(word + 9u), input_f32(word + 10u), input_f32(word + 11u)),
        vec4<f32>(input_f32(word + 12u), input_f32(word + 13u), input_f32(word + 14u), input_f32(word + 15u)),
    );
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

    let vertex_word = vertex * params.vertex_words;
    let history = (params.flags & FLAG_HISTORY) != 0u;
    for (var word = 0u; word < params.vertex_words; word += 1u) {
        if history {
            previous_vertices[vertex_word + word] = output_vertices[vertex_word + word];
        }
        output_vertices[vertex_word + word] = base_vertices[vertex_word + word];
    }

    // Active targets sum in target order from zero, as the CPU did.
    var position_delta = vec3<f32>(0.0);
    var normal_delta = vec3<f32>(0.0);
    if vertex < params.morph_vertex_count {
        for (var index = 0u; index < params.morph_count; index += 1u) {
            let pair = params.morph_offset + index * 2u;
            let target_index = deformation_inputs[pair];
            let weight = input_f32(pair + 1u);
            let word = (target_index * params.morph_vertex_count + vertex) * MORPH_DELTA_WORDS;
            position_delta += delta_vec3(word) * weight;
            normal_delta += delta_vec3(word + 3u) * weight;
        }
    }
    var position = base_vec3(vertex_word) + position_delta;
    var normal = base_vec3(vertex_word + 3u) + normal_delta;
    var tangent = base_vec3(vertex_word + 12u);

    if (params.flags & FLAG_SKINNED) != 0u {
        let influence_word = vertex * 6u;
        let joint01 = deformation_inputs[influence_word];
        let joint23 = deformation_inputs[influence_word + 1u];
        let joints = vec4<u32>(
            joint01 & 0xffffu,
            joint01 >> 16u,
            joint23 & 0xffffu,
            joint23 >> 16u,
        );
        let weights = vec4<f32>(
            input_f32(influence_word + 2u),
            input_f32(influence_word + 3u),
            input_f32(influence_word + 4u),
            input_f32(influence_word + 5u),
        );

        var skinned_position = vec3<f32>(0.0);
        var skinned_normal = vec3<f32>(0.0);
        var skinned_tangent = vec3<f32>(0.0);
        var total_weight = 0.0;
        for (var slot = 0u; slot < 4u; slot += 1u) {
            let weight = weights[slot];
            let joint = joints[slot];
            if weight <= 0.0 || joint >= params.matrix_count {
                continue;
            }
            let matrix = skin_matrix(joint);
            skinned_position += (matrix * vec4<f32>(position, 1.0)).xyz * weight;
            skinned_normal += (matrix * vec4<f32>(normal, 0.0)).xyz * weight;
            skinned_tangent += (matrix * vec4<f32>(tangent, 0.0)).xyz * weight;
            total_weight += weight;
        }

        let inverse_weight = 1.0 / total_weight;
        position = skinned_position * inverse_weight;
        normal = skinned_normal * inverse_weight;
        tangent = skinned_tangent * inverse_weight;
    }

    let final_normal = safe_normalize(normal, vec3<f32>(0.0, 1.0, 0.0));
    let projected_tangent = tangent - final_normal * dot(final_normal, tangent);
    let final_tangent = safe_normalize(projected_tangent, fallback_tangent(final_normal));

    output_vertices[vertex_word] = bitcast<u32>(position.x);
    output_vertices[vertex_word + 1u] = bitcast<u32>(position.y);
    output_vertices[vertex_word + 2u] = bitcast<u32>(position.z);
    output_vertices[vertex_word + 3u] = bitcast<u32>(final_normal.x);
    output_vertices[vertex_word + 4u] = bitcast<u32>(final_normal.y);
    output_vertices[vertex_word + 5u] = bitcast<u32>(final_normal.z);
    output_vertices[vertex_word + 12u] = bitcast<u32>(final_tangent.x);
    output_vertices[vertex_word + 13u] = bitcast<u32>(final_tangent.y);
    output_vertices[vertex_word + 14u] = bitcast<u32>(final_tangent.z);
    output_vertices[vertex_word + 15u] = bitcast<u32>(select(1.0, -1.0, base_f32(vertex_word + 15u) < 0.0));
}
