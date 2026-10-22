// post/exposure_histogram.wgsl - Measure the luminance of a camera view
//
// Counts the log2 luminance of the view's pre-exposed HDR colour, sampled at
// the centre of each cell of a grid laid evenly over the view, in 256 bins.
// Bin 0 counts black points, points darker than the range and those that
// are not a number; bins 1 to 255 split the log2 range from `min_log2` evenly,
// the last also counting brighter points. Each point adds its metering
// weight to its bin.
//
// Each point adds itself to the histogram, which the CPU cleared before the
// pass. The points count straight into the storage buffer: counting them in
// workgroup memory first would index workgroup atomics, which the SPIR-V
// target's bounds checks cannot guard.

struct HistogramParams {
    grid: vec2<u32>,
    min_log2: f32,
    log2_range: f32,
    // 0 average, 1 centre weighted, 2 spot.
    metering: u32,
};

@group(0) @binding(0) var<uniform> params: HistogramParams;
@group(0) @binding(1) var color: texture_2d<f32>;
@group(0) @binding(2) var<storage, read_write> histogram: array<atomic<u32>, 256>;

fn luminance_bin(luminance: f32) -> u32 {
    let log2_luminance = log2(luminance);
    // Also false for a point that is not a number.
    if !(luminance > 0.0) || !(log2_luminance >= params.min_log2) {
        return 0u;
    }
    let position = min((log2_luminance - params.min_log2) / params.log2_range, 1.0);
    return 1u + min(u32(position * 255.0), 254u);
}

// How much the point at `cell`, in 0 to 1 across the view, counts: its
// distance from the centre is measured in view pixels, as a share of half
// the view's shorter side.
fn metering_weight(cell: vec2<f32>, size: vec2<f32>) -> u32 {
    if params.metering == 0u {
        return 1u;
    }
    let radius = length((cell - 0.5) * size) / (0.5 * min(size.x, size.y));
    if params.metering == 1u {
        let falloff = max(1.0 - radius, 0.0);
        return 1u + u32(15.0 * falloff * falloff);
    }
    return select(0u, 1u, radius <= 0.2);
}

@compute @workgroup_size(16, 16, 1)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.grid.x || gid.y >= params.grid.y {
        return;
    }
    let size = textureDimensions(color);
    let cell = (vec2<f32>(gid.xy) + 0.5) / vec2<f32>(params.grid);
    let weight = metering_weight(cell, vec2<f32>(size));
    if weight == 0u {
        return;
    }
    let texel = min(vec2<u32>(cell * vec2<f32>(size)), size - 1u);
    let rgb = textureLoad(color, vec2<i32>(texel), 0).rgb;
    let luminance = dot(rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    atomicAdd(&histogram[luminance_bin(luminance)], weight);
}
