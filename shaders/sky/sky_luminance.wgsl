// sky/sky_luminance.wgsl - The luminance of the sky along one direction,
// lit by the atmosphere lights of `view` (Hillaire 2020), marched through
// the medium from the view to the top of the atmosphere, or to the ground
// for rays that meet it: the ground itself is not drawn. It carries
// whatever exposure the lights' illuminance does.

#import "atmosphere.wgsl"

// Steps along each ray, squeezed towards the view, where the air is
// densest along the rays that graze the horizon.
const SKY_LUMINANCE_STEPS: u32 = 30u;
const SKY_LUMINANCE_STEP_OFFSET: f32 = 0.3;

struct AtmosphereTransport {
    luminance: vec3<f32>,
    transmittance: vec3<f32>,
};

fn atmosphere_transport(
    a: Atmosphere,
    view: SkyView,
    transmittance_lut: texture_2d<f32>,
    multiscattering_lut: texture_2d<f32>,
    lut_sampler: sampler,
    direction: vec3<f32>,
    max_distance: f32,
) -> AtmosphereTransport {
    let r = view.radius;
    let mu = direction.y;
    var ray_length = atmosphere_distance_to_top(a, r, mu);
    if atmosphere_ray_hits_ground(a, r, mu) {
        ray_length = atmosphere_distance_to_ground(a, r, mu);
    }
    ray_length = min(ray_length, max(max_distance, 0.0));
    var phases: array<vec2<f32>, 2>;
    for (var light = 0u; light < 2u; light++) {
        let cos_theta = dot(direction, view.lights[light].direction);
        phases[light] = vec2<f32>(
            atmosphere_rayleigh_phase(cos_theta),
            atmosphere_mie_phase(cos_theta, a.mie_anisotropy),
        );
    }

    let origin = vec3<f32>(0.0, r, 0.0);
    var luminance = vec3<f32>(0.0);
    var throughput = vec3<f32>(1.0);
    for (var index = 0u; index < SKY_LUMINANCE_STEPS; index++) {
        let start = f32(index) / f32(SKY_LUMINANCE_STEPS);
        let end = f32(index + 1u) / f32(SKY_LUMINANCE_STEPS);
        let dt = ray_length * (end * end - start * start);
        let t = ray_length * start * start + SKY_LUMINANCE_STEP_OFFSET * dt;
        let position = origin + t * direction;
        let height = length(position);
        let up = position / height;
        let medium = atmosphere_sample(a, atmosphere_altitude_along(a, r, mu, t));
        let step_transmittance = exp(-medium.extinction * dt);
        var source = vec3<f32>(0.0);
        for (var light = 0u; light < 2u; light++) {
            let sky_light = view.lights[light];
            let light_mu = dot(sky_light.direction, up);
            let direct = atmosphere_transmittance_to_top(
                a, transmittance_lut, lut_sampler, height, light_mu);
            let multiple = textureSampleLevel(
                multiscattering_lut,
                lut_sampler,
                atmosphere_multiscattering_uv(a, height, light_mu),
                0.0,
            ).rgb;
            let phase = phases[light];
            let single = direct * (medium.rayleigh * phase.x + medium.mie * phase.y);
            source += sky_light.illuminance * (single + multiple * medium.scattering);
        }
        luminance += throughput * atmosphere_integrate_step(
            source, medium.extinction, step_transmittance, dt);
        throughput *= step_transmittance;
    }
    return AtmosphereTransport(luminance, throughput);
}

fn atmosphere_sky_luminance(
    a: Atmosphere,
    view: SkyView,
    transmittance_lut: texture_2d<f32>,
    multiscattering_lut: texture_2d<f32>,
    lut_sampler: sampler,
    direction: vec3<f32>,
) -> vec3<f32> {
    return atmosphere_transport(a, view, transmittance_lut, multiscattering_lut,
        lut_sampler, direction, 1.0e30).luminance;
}
