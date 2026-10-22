// sky/multiscattering_lut.wgsl - The luminance that light scattered more
// than once adds at each altitude, for each sun zenith angle, under a sun of
// unit illuminance (Hillaire 2020). Second-order scattering, gathered with
// an isotropic phase over 64 directions, is divided by one minus the share
// of light the medium scatters back, the sum of every higher order.

#import "atmosphere.wgsl"
#import "../fullscreen.wgsl"

@group(0) @binding(0) var<uniform> atmosphere: Atmosphere;
@group(0) @binding(1) var transmittance_lut: texture_2d<f32>;
@group(0) @binding(2) var lut_sampler: sampler;

const DIRECTIONS_PER_AXIS: u32 = 8u;
const STEPS: u32 = 20u;
// Where in each step the medium is sampled, as Hillaire's reference does.
const STEP_OFFSET: f32 = 0.3;

fn transmittance_to_sun(r: f32, sun_mu: f32) -> vec3<f32> {
    if atmosphere_ray_hits_ground(atmosphere, r, sun_mu) {
        return vec3<f32>(0.0);
    }
    let uv = atmosphere_transmittance_uv(atmosphere, r, sun_mu);
    return textureSampleLevel(transmittance_lut, lut_sampler, uv, 0.0).rgb;
}

@fragment
fn fs_main(in: FullscreenOutput) -> @location(0) vec4<f32> {
    let unit = atmosphere_lut_unit(in.position.xy, MULTISCATTERING_LUT_SIZE);
    let sun_cos = clamp(unit.x * 2.0 - 1.0, -1.0, 1.0);
    let sun = vec3<f32>(0.0, sun_cos, sqrt(max(1.0 - sun_cos * sun_cos, 0.0)));
    let r = atmosphere_multiscattering_radius(atmosphere, unit.y);
    let origin = vec3<f32>(0.0, r, 0.0);

    var luminance = vec3<f32>(0.0);
    var transfer = vec3<f32>(0.0);
    for (var i = 0u; i < DIRECTIONS_PER_AXIS; i++) {
        for (var j = 0u; j < DIRECTIONS_PER_AXIS; j++) {
            let theta = TWO_PI * (f32(i) + 0.5) / f32(DIRECTIONS_PER_AXIS);
            let cos_phi = 1.0 - 2.0 * (f32(j) + 0.5) / f32(DIRECTIONS_PER_AXIS);
            let sin_phi = sqrt(max(1.0 - cos_phi * cos_phi, 0.0));
            let direction = vec3<f32>(cos(theta) * sin_phi, cos_phi, sin(theta) * sin_phi);
            let mu = direction.y;
            let hits_ground = atmosphere_ray_hits_ground(atmosphere, r, mu);
            var ray_length = atmosphere_distance_to_top(atmosphere, r, mu);
            if hits_ground {
                ray_length = atmosphere_distance_to_ground(atmosphere, r, mu);
            }
            let dt = ray_length / f32(STEPS);
            var throughput = vec3<f32>(1.0);
            for (var index = 0u; index < STEPS; index++) {
                let t = (f32(index) + STEP_OFFSET) * dt;
                let position = origin + t * direction;
                let height = length(position);
                let altitude = atmosphere_altitude_along(atmosphere, r, mu, t);
                let medium = atmosphere_sample(atmosphere, altitude);
                let step_transmittance = exp(-medium.extinction * dt);
                let sun_light = transmittance_to_sun(height, dot(sun, position) / height);
                let scattered = sun_light * medium.scattering / (4.0 * PI);
                luminance += throughput * atmosphere_integrate_step(
                    scattered, medium.extinction, step_transmittance, dt);
                transfer += throughput * atmosphere_integrate_step(
                    medium.scattering, medium.extinction, step_transmittance, dt);
                throughput *= step_transmittance;
            }
            if hits_ground {
                let ground = origin + ray_length * direction;
                let up = normalize(ground);
                let sun_mu = dot(sun, up);
                luminance += throughput * transmittance_to_sun(atmosphere.bottom_radius, sun_mu)
                    * saturate(sun_mu) * atmosphere.ground_albedo * INV_PI;
            }
        }
    }
    let directions = f32(DIRECTIONS_PER_AXIS * DIRECTIONS_PER_AXIS);
    luminance /= directions;
    transfer /= directions;
    return vec4<f32>(luminance / max(vec3<f32>(1.0) - transfer, vec3<f32>(1e-3)), 1.0);
}
