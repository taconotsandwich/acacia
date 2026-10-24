// sky/transmittance_lut.wgsl - The share of light that survives from each
// point of the atmosphere to its top, for each zenith angle that does not
// meet the ground.

#import "atmosphere.wgsl"
#import "../fullscreen.wgsl"

@group(0) @binding(0) var<uniform> atmosphere: Atmosphere;

// Midpoint steps along each ray; they stay within 1% of the CPU model's
// 500-step integral.
const TRANSMITTANCE_STEPS: u32 = 64u;

@fragment
fn fs_main(in: FullscreenOutput) -> @location(0) vec4<f32> {
    let unit = atmosphere_lut_unit(in.position.xy, TRANSMITTANCE_LUT_SIZE);
    let r_mu = atmosphere_transmittance_r_mu(atmosphere, unit);
    let r = r_mu.x;
    let mu = r_mu.y;
    let dt = atmosphere_distance_to_top(atmosphere, r, mu) / f32(TRANSMITTANCE_STEPS);
    var depth = vec3<f32>(0.0);
    for (var index = 0u; index < TRANSMITTANCE_STEPS; index++) {
        let t = (f32(index) + 0.5) * dt;
        let altitude = atmosphere_altitude_along(atmosphere, r, mu, t);
        depth += atmosphere_sample(atmosphere, altitude).extinction;
    }
    return vec4<f32>(exp(-depth * dt), 1.0);
}
