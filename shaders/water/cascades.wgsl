struct Parameters {
    size: u32,
    choppiness: f32,
    padding: vec2<u32>,
}

@group(0) @binding(0) var<uniform> parameters: Parameters;
@group(0) @binding(1) var<storage, read> source: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read_write> destination: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read> phases: array<f32>;

var<workgroup> even: array<vec4<f32>, 256>;
var<workgroup> odd: array<vec4<f32>, 256>;

fn multiply(a: vec2<f32>, b: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(a.x * b.x - a.y * b.y, a.x * b.y + a.y * b.x);
}

fn signed_bin(index: u32) -> f32 {
    if index < parameters.size / 2u {
        return f32(index);
    }
    return f32(index) - f32(parameters.size);
}

@compute @workgroup_size(64)
fn evolve(@builtin(global_invocation_id) invocation: vec3<u32>) {
    let index = invocation.x;
    let size = parameters.size;
    if index >= size * size {
        return;
    }
    let amplitudes = source[index];
    let phase = vec2<f32>(cos(phases[index]), sin(phases[index]));
    let height = multiply(amplitudes.xy, phase * vec2<f32>(1.0, -1.0))
        + multiply(amplitudes.zw * vec2<f32>(1.0, -1.0), phase);
    let wave = vec2<f32>(signed_bin(index % size), signed_bin(index / size));
    var direction = vec2<f32>(0.0);
    if dot(wave, wave) > 0.0 {
        direction = normalize(wave);
    }
    let vertical = height * (1.0 - direction.x);
    let lateral = vec2<f32>(-height.y, height.x) * direction.y;
    destination[index] = vec4<f32>(vertical, lateral);
}

fn grid_index(line: u32, point: u32, columns: bool) -> u32 {
    if columns {
        return point * parameters.size + line;
    }
    return line * parameters.size + point;
}

// Radix-two Stockham autosort: every stage reads two half-lines and
// scatters adjacent butterflies. No bit-reversal permutation is needed.
fn inverse_line(lane: u32, line: u32, columns: bool) {
    let size = parameters.size;
    for (var point = lane; point < size; point += 64u) {
        even[point] = source[grid_index(line, point, columns)];
    }
    workgroupBarrier();
    for (var span = 1u; span < size; span *= 2u) {
        for (var butterfly = lane; butterfly < size / 2u; butterfly += 64u) {
            let offset = butterfly % span;
            let angle = 6.283185307179586 * f32(offset) / f32(2u * span);
            let twiddle = vec2<f32>(cos(angle), sin(angle));
            let a = even[butterfly];
            let b = even[butterfly + size / 2u];
            let rotated = vec4<f32>(multiply(b.xy, twiddle), multiply(b.zw, twiddle));
            let index = 2u * butterfly - offset;
            odd[index] = a + rotated;
            odd[index + span] = a - rotated;
        }
        workgroupBarrier();
        for (var point = lane; point < size; point += 64u) {
            even[point] = odd[point];
        }
        workgroupBarrier();
    }
    for (var point = lane; point < size; point += 64u) {
        var value = even[point];
        if columns {
            value = vec4<f32>(parameters.choppiness * value.y, value.x,
                parameters.choppiness * value.z, 0.0);
        }
        destination[grid_index(line, point, columns)] = value;
    }
}

@compute @workgroup_size(64)
fn rows(@builtin(local_invocation_index) lane: u32, @builtin(workgroup_id) group: vec3<u32>) {
    inverse_line(lane, group.x, false);
}

@compute @workgroup_size(64)
fn columns(@builtin(local_invocation_index) lane: u32, @builtin(workgroup_id) group: vec3<u32>) {
    inverse_line(lane, group.x, true);
}
