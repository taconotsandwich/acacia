#import "../sky/atmosphere.wgsl"
#import "../common/sh_l2.wgsl"
#import "interval.wgsl"

struct CloudParameters {
    layer: vec4<f32>, // bottom metres, thickness, coverage, type
    optics: vec4<f32>, // extinction / metre, albedo, range metres, steps
    offset: vec4<f32>, // advected world offset xyz, sky pre-exposure
    lights: array<SkyLight, 2>,
};

@group(1) @binding(0) var<uniform> clouds: CloudParameters;
@group(1) @binding(1) var cloud_base: texture_3d<f32>;
@group(1) @binding(2) var cloud_detail: texture_3d<f32>;
@group(1) @binding(3) var cloud_weather: texture_2d<f32>;
@group(1) @binding(4) var cloud_sampler: sampler;
struct CloudSky { coefficients: array<vec4<f32>, 9> };
@group(1) @binding(5) var<uniform> cloud_sky: CloudSky;

fn cloud_density(position: vec3<f32>) -> f32 {
    let height = (position.y - clouds.layer.x) / clouds.layer.y;
    if height <= 0.0 || height >= 1.0 { return 0.0; }
    let advected = position - clouds.offset.xyz;
    let weather = textureSampleLevel(cloud_weather, cloud_sampler, advected.xz / 100000.0, 0.0).rg;
    let coverage = clouds.layer.z * weather.r;
    if coverage <= 0.0 { return 0.0; }
    let cloud_type = clouds.layer.w * weather.g;
    let top = mix(0.35, 1.0, cloud_type);
    let profile = smoothstep(0.0, 0.1, height) * (1.0 - smoothstep(top * 0.65, top, height));
    let base = textureSampleLevel(cloud_base, cloud_sampler, advected / 10000.0, 0.0);
    let detail = textureSampleLevel(cloud_detail, cloud_sampler, advected / 1000.0, 0.0).rgb;
    let erosion = dot(detail, vec3<f32>(0.625, 0.25, 0.125));
    let shape = clamp((base.r - (1.0 - coverage) * 0.75) / max(coverage, 0.001), 0.0, 1.0);
    return profile * max(shape - erosion * 0.15, 0.0);
}

fn cloud_light_optical_depth(position: vec3<f32>, direction: vec3<f32>) -> f32 {
    let interval = cloud_interval(clouds.layer.xy, position, direction, clouds.optics.z);
    let step = (interval.y - interval.x) / 8.0;
    var density = 0.0;
    for (var sample = 0u; sample < 8u; sample++) {
        density += cloud_density(position + direction * (interval.x + (f32(sample) + 0.5) * step));
    }
    return clouds.optics.x * density * step;
}

fn cloud_phase(cosine: f32, g: f32) -> f32 {
    let denominator = max(1.0 + g * g - 2.0 * g * cosine, 0.001);
    return (1.0 - g * g) / (4.0 * 3.14159265359 * denominator * sqrt(denominator));
}

fn cloud_incident(position: vec3<f32>, direction: vec3<f32>) -> vec3<f32> {
    var incident = mix(
        sh_l2_phase(cloud_sky.coefficients, direction, -0.25),
        sh_l2_phase(cloud_sky.coefficients, direction, 0.65), 0.8) * clouds.offset.w;
    for (var index = 0u; index < 2u; index++) {
        let light = clouds.lights[index];
        if any(light.illuminance > vec3<f32>(0.0)) {
            let cosine = dot(direction, light.direction);
            let optical_depth = cloud_light_optical_depth(position, light.direction);
            var amplitude = 1.0;
            var extinction_scale = 1.0;
            var anisotropy_scale = 1.0;
            // Two reduced-extinction, isotropized octaves approximate
            // subsequent scattering orders; absorption reduces each order.
            for (var order = 0u; order < 3u; order++) {
                let phase = mix(cloud_phase(cosine, -0.25 * anisotropy_scale),
                    cloud_phase(cosine, 0.65 * anisotropy_scale), 0.8);
                incident += light.illuminance * phase * amplitude * exp(-optical_depth * extinction_scale);
                amplitude *= 0.5 * clouds.optics.y;
                extinction_scale *= 0.5;
                anisotropy_scale *= 0.5;
            }
        }
    }
    return incident;
}

struct CloudSample {
    transport: vec4<f32>,
    position: vec3<f32>,
    radius: f32,
};

fn cloud_march(origin: vec3<f32>, direction: vec3<f32>, limit: f32) -> CloudSample {
    let interval = cloud_interval(clouds.layer.xy, origin, direction, min(limit, clouds.optics.z));
    let steps = max(u32(clouds.optics.w), 1u);
    let step = (interval.y - interval.x) / f32(steps);
    var luminance = vec3<f32>(0.0);
    var transmission = 1.0;
    var mass = 0.0;
    var weighted_distance = 0.0;
    var first = interval.y;
    var last = interval.x;
    if step > 0.0 {
        for (var sample = 0u; sample < steps; sample++) {
            let distance = interval.x + (f32(sample) + 0.5) * step;
            let position = origin + direction * distance;
            let density = cloud_density(position);
            if density > 0.0 {
                let segment = exp(-density * clouds.optics.x * step);
                let weight = transmission * (1.0 - segment);
                luminance += weight * clouds.optics.y * cloud_incident(position, direction);
                if weight > 0.0 {
                    mass += weight;
                    weighted_distance += weight * distance;
                    // Include the finite contributing segment before early exit.
                    first = min(first, max(interval.x, interval.x + f32(sample) * step));
                    last = max(last, min(interval.y, interval.x + (f32(sample) + 1.0) * step));
                }
                transmission *= segment;
                if transmission < 0.001 { break; }
            }
        }
    }
    var centre = vec3<f32>(0.0);
    var radius = -2.0;
    if mass > 0.0 {
        centre = origin + direction * (weighted_distance / mass);
        radius = max(distance(centre, origin + direction * first),
            distance(centre, origin + direction * last));
        // Round the finite support outward; never retain radiance with a
        // tighter bound just because its centroid moved.
        radius = bitcast<f32>(bitcast<u32>(radius) + 2u);
    }
    return CloudSample(vec4<f32>(min(luminance, vec3<f32>(HALF_MAX)), transmission), centre, radius);
}
