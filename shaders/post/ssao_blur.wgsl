// post/ssao_blur.wgsl - Bilateral edge-aware blur for SSAO

@group(0) @binding(0) var input_tex: texture_2d<f32>;
@group(0) @binding(1) var output_tex: texture_storage_2d<r32float, write>;

const BLUR_RADIUS: i32 = 3;
const DEPTH_THRESHOLD: f32 = 0.005;

@compute @workgroup_size(8, 8, 1)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = textureDimensions(output_tex);
    if gid.x >= dims.x || gid.y >= dims.y {
        return;
    }

    let center = textureLoad(input_tex, vec2<i32>(gid.xy), 0).r;
    var sum = 0.0;
    var weight_sum = 0.0;

    for (var dy = -BLUR_RADIUS; dy <= BLUR_RADIUS; dy = dy + 1) {
        for (var dx = -BLUR_RADIUS; dx <= BLUR_RADIUS; dx = dx + 1) {
            let coord = vec2<i32>(gid.xy) + vec2<i32>(dx, dy);
            if coord.x < 0 || coord.y < 0 || coord.x >= i32(dims.x) || coord.y >= i32(dims.y) {
                continue;
            }

            let sample_val = textureLoad(input_tex, coord, 0).r;

            // Spatial weight (simple box for now, could use Gaussian)
            let spatial = 1.0;

            // Range weight based on value similarity (bilateral)
            let diff = abs(sample_val - center);
            let range_weight = exp(-diff * diff / (2.0 * DEPTH_THRESHOLD * DEPTH_THRESHOLD));

            let w = spatial * range_weight;
            sum += sample_val * w;
            weight_sum += w;
        }
    }

    let result = sum / max(weight_sum, 0.001);
    textureStore(output_tex, vec2<i32>(gid.xy), vec4<f32>(result, 0.0, 0.0, 0.0));
}
