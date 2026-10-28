#import "../fullscreen.wgsl"
#import "ray.wgsl"

@group(0) @binding(0) var<uniform> camera: AcaciaCameraUniforms;
@group(0) @binding(1) var cloud_transport: texture_2d<f32>;
@group(0) @binding(2) var cloud_background: texture_2d<f32>;
@group(0) @binding(3) var cloud_depth: texture_2d<f32>;
@group(0) @binding(4) var scene_depth: texture_depth_2d;
@group(0) @binding(5) var cloud_sampler: sampler;

@fragment
fn fs_surface(in: FullscreenOutput) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(in.position.xy);
    let depth = textureLoad(scene_depth, pixel, 0);
    if depth >= 1.0 {
        return textureSampleLevel(cloud_background, cloud_sampler, in.uv, 0.0);
    }
    let ray = cloud_ray(in.uv, camera);
    let distance = cloud_scene_distance(in.uv, depth, ray, camera);
    let size = textureDimensions(cloud_transport);
    let position = in.uv * vec2<f32>(size) - 0.5;
    let low = vec2<i32>(floor(position));
    let fraction = fract(position);
    let tolerance = max(1.0, distance * 0.02);
    var total = 0.0;
    var weighted = vec4<f32>(0.0);
    for (var y = 0i; y < 2i; y++) {
        for (var x = 0i; x < 2i; x++) {
            let at = clamp(low + vec2<i32>(x, y), vec2<i32>(0), vec2<i32>(size) - vec2<i32>(1));
            let sample_depth = textureLoad(cloud_depth, at, 0).r;
            // Device-depth order admits equal surface planes across ray
            // angles, while excluding every endpoint behind this surface.
            if sample_depth > depth { continue; }
            let sample_distance = cloud_scene_distance(in.uv, sample_depth, ray, camera);
            let spatial = select(1.0 - fraction.x, fraction.x, x == 1i)
                * select(1.0 - fraction.y, fraction.y, y == 1i);
            let weight = spatial * exp(-abs(sample_distance - distance) / tolerance);
            let column = textureLoad(cloud_transport, at, 0);
            // Zero opacity remains exactly transparent after reconstruction.
            weighted += vec4<f32>(column.rgb, 1.0 - column.a) * weight;
            total += weight;
        }
    }
    if total <= 1.0e-6 { return vec4<f32>(0.0, 0.0, 0.0, 1.0); }
    return vec4<f32>(weighted.rgb / total, 1.0 - weighted.a / total);
}

@fragment
fn fs_background(in: FullscreenOutput) -> @location(0) vec4<f32> {
    return textureSampleLevel(cloud_background, cloud_sampler, in.uv, 0.0);
}
