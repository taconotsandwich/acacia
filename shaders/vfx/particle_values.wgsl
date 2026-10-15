// Compiled-value evaluation for the GPU particle kernels.
//
// Imported after `particle_common.wgsl` by every shader that evaluates the
// effect's values. The importer declares the two bindings this reads:
//
//   var<uniform> program: GpuProgram;   the encoded effect + parameters
//   var luts: texture_2d<f32>;          one 64-texel row per baked curve
//
// Mirrors `compiled/lut.rs` (`LutAtlas::sample`) and `compiled/values.rs`
// (`CompiledValue::eval`, `CompiledColor::eval`).

// `LutAtlas::sample`: row `row` at `x` (clamped to [0, 1]), interpolated
// between the two nearest taps; a row that does not exist reads zero.
fn lut_sample(row: u32, x: f32) -> vec4<f32> {
    let rows = textureDimensions(luts).y;
    if (row >= rows) {
        return vec4<f32>(0.0);
    }
    var t = 0.0;
    if (is_finite_f32(x)) {
        t = clamp(x, 0.0, 1.0);
    }
    let last = f32(LUT_WIDTH - 1u);
    let f = t * last;
    let lo = floor(f);
    let hi = min(lo + 1.0, last);
    let a = textureLoad(luts, vec2<i32>(i32(lo), i32(row)), 0);
    let b = textureLoad(luts, vec2<i32>(i32(hi), i32(row)), 0);
    let s = f - lo;
    return a * (1.0 - s) + b * s;
}

// `compiled::random_blend`: lerp `a` toward `b` with one shared random draw
// on `channel`, or one per component on `channel + component`.
fn random_blend(
    a: vec4<f32>,
    b: vec4<f32>,
    components: u32,
    per_component: bool,
    seed: u32,
    channel: u32,
) -> vec4<f32> {
    var out = a;
    let shared_t = rand_channel(seed, channel);
    for (var c = 0u; c < components; c = c + 1u) {
        var t = shared_t;
        if (per_component) {
            t = rand_channel(seed, channel + c);
        }
        out[c] = a[c] + (b[c] - a[c]) * t;
    }
    return out;
}

// Evaluate value `index` at `x` for the particle drawing from `seed` on
// `channel`. Scalars use `.x`, vectors their leading components.
fn value_eval(index: u32, x: f32, seed: u32, channel: u32) -> vec4<f32> {
    let value = program.values[min(index, MAX_VALUES - 1u)];
    let kind = value.head.x & 0xffu;
    let components = (value.head.x >> 8u) & 0xfu;
    let per_component = ((value.head.x >> 16u) & 1u) != 0u;
    let multiplier = bitcast<f32>(value.head.w);
    switch (kind) {
        case VALUE_RANGE: {
            return random_blend(value.a, value.b, components, per_component, seed, channel);
        }
        case VALUE_CURVE: {
            return lut_sample(value.head.y, x) * multiplier;
        }
        case VALUE_RANGE_CURVE: {
            let a = lut_sample(value.head.y, x);
            let b = lut_sample(value.head.z, x);
            return random_blend(a, b, components, per_component, seed, channel) * multiplier;
        }
        case VALUE_PARAMETER: {
            var parameter = vec4<f32>(0.0);
            if (value.head.z < MAX_PARAMETERS) {
                parameter = program.parameters[value.head.z];
            }
            return parameter * multiplier;
        }
        case VALUE_GRADIENT: {
            return lut_sample(value.head.y, x);
        }
        case VALUE_TWO_GRADIENTS: {
            let a = lut_sample(value.head.y, x);
            let b = lut_sample(value.head.z, x);
            let t = rand_channel(seed, channel);
            return a * (1.0 - t) + b * t;
        }
        case VALUE_RANDOM_COLOR: {
            return lut_sample(value.head.y, rand_channel(seed, channel));
        }
        case VALUE_COLOR_PARAMETER: {
            var color = vec4<f32>(1.0);
            if (value.head.z < MAX_PARAMETERS) {
                color = program.parameters[value.head.z];
            }
            return vec4<f32>(color.xyz * multiplier, color.w);
        }
        default: {
            return value.a;
        }
    }
}

fn value_scalar(index: u32, x: f32, seed: u32, channel: u32) -> f32 {
    return value_eval(index, x, seed, channel).x;
}

fn value_vec3(index: u32, x: f32, seed: u32, channel: u32) -> vec3<f32> {
    return value_eval(index, x, seed, channel).xyz;
}
