// sky/sky_view_lut.wgsl - The luminance of the sky in every direction from
// the view, lit by the scene's atmosphere lights (Hillaire 2020). It is
// scene-referred cd/m^2 already multiplied by the view's pre-exposure, which
// the lights' illuminance carries. The ground is not drawn: rays that meet
// it stop there.

#import "atmosphere.wgsl"
#import "../fullscreen.wgsl"

struct SkyLight {
    // Towards the light.
    direction: vec3<f32>,
    // Above the atmosphere, times the view's pre-exposure; zero for no light.
    illuminance: vec3<f32>,
};

// Matches `GpuSkyView` in acacia-environment's atmosphere_luts/sky_view.rs.
struct SkyView {
    lights: array<SkyLight, 2>,
    // The view's distance from the planet's centre, in the atmosphere.
    radius: f32,
    _pad0: f32,
    _pad1: f32,
    _pad2: f32,
};

@group(0) @binding(0) var<uniform> atmosphere: Atmosphere;
@group(0) @binding(1) var<uniform> view: SkyView;
@group(0) @binding(2) var transmittance_lut: texture_2d<f32>;
@group(0) @binding(3) var multiscattering_lut: texture_2d<f32>;
@group(0) @binding(4) var lut_sampler: sampler;

// Steps along each ray, squeezed towards the view, where the air is
// densest along the rays that graze the horizon.
const STEPS: u32 = 30u;
const STEP_OFFSET: f32 = 0.3;

@fragment
fn fs_main(in: FullscreenOutput) -> @location(0) vec4<f32> {
    let r = view.radius;
    let direction = atmosphere_sky_view_direction(atmosphere, r, in.position.xy);
    let mu = direction.y;
    var ray_length = atmosphere_distance_to_top(atmosphere, r, mu);
    if atmosphere_ray_hits_ground(atmosphere, r, mu) {
        ray_length = atmosphere_distance_to_ground(atmosphere, r, mu);
    }
    var phases: array<vec2<f32>, 2>;
    for (var light = 0u; light < 2u; light++) {
        let cos_theta = dot(direction, view.lights[light].direction);
        phases[light] = vec2<f32>(
            atmosphere_rayleigh_phase(cos_theta),
            atmosphere_mie_phase(cos_theta, atmosphere.mie_anisotropy),
        );
    }

    let origin = vec3<f32>(0.0, r, 0.0);
    var luminance = vec3<f32>(0.0);
    var throughput = vec3<f32>(1.0);
    for (var index = 0u; index < STEPS; index++) {
        let start = f32(index) / f32(STEPS);
        let end = f32(index + 1u) / f32(STEPS);
        let dt = ray_length * (end * end - start * start);
        let t = ray_length * start * start + STEP_OFFSET * dt;
        let position = origin + t * direction;
        let height = length(position);
        let up = position / height;
        let medium = atmosphere_sample(atmosphere, atmosphere_altitude_along(atmosphere, r, mu, t));
        let step_transmittance = exp(-medium.extinction * dt);
        var source = vec3<f32>(0.0);
        for (var light = 0u; light < 2u; light++) {
            let sky_light = view.lights[light];
            let light_mu = dot(sky_light.direction, up);
            let direct = atmosphere_transmittance_to_top(
                atmosphere, transmittance_lut, lut_sampler, height, light_mu);
            let multiple = textureSampleLevel(
                multiscattering_lut,
                lut_sampler,
                atmosphere_multiscattering_uv(atmosphere, height, light_mu),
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
    return vec4<f32>(min(luminance, vec3<f32>(HALF_MAX)), 1.0);
}
