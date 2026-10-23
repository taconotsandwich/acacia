// Dimensionless sunlight transmission at the current view. The values
// stay one without an atmosphere; exposure is applied by each shading path.
struct AtmosphereTransmittance {
    lights: array<vec4<f32>, 2>,
};

@group(1) @binding(17)
var<uniform> atmosphere_transmittance: AtmosphereTransmittance;

fn atmosphere_light_transmittance(light_type: f32, role: u32) -> vec3<f32> {
    if (light_type == 0.0 && role >= 1u && role <= 2u) {
        return atmosphere_transmittance.lights[role - 1u].rgb;
    }
    return vec3<f32>(1.0);
}
